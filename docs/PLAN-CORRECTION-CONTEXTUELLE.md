# Dictée contextuelle et correction du texte existant : plan

État au 7 décembre 2026, version 1.3.1 (Windows). Ce document décrit deux fonctionnalités et la façon de les construire :

1. **Dictée contextuelle** : la réécriture tient compte de ce qui est déjà écrit dans le champ (et des dictées précédentes), et peut réécrire la phrase en cours quand on ajoute des mots au milieu.
2. **Correction du texte existant** : corriger l'orthographe et la grammaire d'un texte déjà tapé, pour remplacer LanguageTool.

## En bref

- **On part de loin, pas de zéro.** Le pipeline a déjà une passe de réécriture par un LLM (Voxtral puis Mistral Medium, Gemini en secours), avec style, niveau de correction et type d'app. `caret.rs` interroge déjà le champ actif par UI Automation pour placer la pilule. Il « suffit » de lire aussi le texte autour du curseur et de le donner au prompt.
- **Le vrai risque n'est pas le LLM, c'est le remplacement du texte dans une app tierce.** Ajouter du texte (comme aujourd'hui) est fiable partout. Remplacer une phrase déjà écrite demande de la sélectionner dans l'app cible, ce qui marche bien dans la plupart des champs mais pas dans tous. D'où un découpage en niveaux : d'abord « je lis le contexte mais j'ajoute seulement », ensuite « je remplace la phrase ».
- **Le coût reste faible** : environ +50 % par dictée (+0,1 centime), soit 2 à 3 $ de plus par mois pour un usage intensif. La correction à la demande coûte 0,2 à 0,5 centime par paragraphe. Voir [Coûts](#5-coûts).
- **Premier bench (7 décembre)** : avec le texte du champ, Mistral Medium donne le texte attendu dans 13 à 14 cas de dictée sur 14, contre 3 sans. Mistral Small ne sait pas exploiter le contexte (6 sur 14) mais corrige aussi bien que Medium (11 à 12 cas sur 15) pour dix fois moins cher. Voir [Résultats du bench](#7-résultats-du-premier-bench).
- **Recommandation** : livrer dans l'ordre niveau 1 → niveau 2 → correction à la demande. Ne pas viser le soulignement en continu « façon LanguageTool » dans toutes les apps : c'est ce que LanguageTool fait avec une extension par navigateur et un complément Office, pas avec une surcouche globale, et ce serait le chantier le plus long et le plus fragile.

---

## 1. Ce qu'on ajoute, vu par l'utilisateur

| Niveau | Ce que ça fait | Exemple |
|---|---|---|
| **Niveau 1 : dictée qui lit le contexte** | Le texte dicté est réécrit pour s'enchaîner avec ce qui précède. Il n'est qu'**ajouté** au curseur, rien n'est modifié avant. | Le champ contient « Je t'envoie le devis demain, » ; on dicte « et la facture aussi ». Résultat : « et la facture aussi. » (minuscule, pas de majuscule parasite, espace correct). On dicte « elle est prête » après « La maquette » : accord au féminin respecté. |
| **Niveau 2 : réécriture de la phrase en cours** | Quand on dicte au milieu d'une phrase (ou juste après), la phrase entière est réécrite pour rester correcte, puis **remplacée** dans le champ. | Le champ contient « On se voit mardi pour la réunion. » ; curseur avant « pour », on dicte « avec Paul et Marie ». Résultat : « On se voit mardi avec Paul et Marie pour la réunion. » |
| **Correction du texte existant** | Un raccourci (ou un clic sur le bouton flottant) corrige la sélection, ou le paragraphe courant, et montre les changements avant de les appliquer. | Sélectionner un paragraphe, appuyer sur le raccourci, valider : orthographe, accords et ponctuation corrigés. |

Réglages proposés (page **Styles**, par type d'app, comme le style actuel) :

- **Utiliser le texte du champ** : non / lire seulement (niveau 1) / réécrire la phrase (niveau 2).
- **Style d'écriture** : les trois styles actuels, plus un **style personnalisé** en texte libre (« phrases courtes, vouvoiement, pas d'anglicismes »). C'est le « style prédéfini » qui s'applique aussi bien à la dictée qu'à la correction.
- **Apps exclues** : liste d'apps où le texte du champ n'est jamais lu ni envoyé (gestionnaires de mots de passe, banque…).

---

## 2. Comment c'est fait techniquement

### 2.1 Lire le texte autour du curseur

UI Automation donne, pour la plupart des champs (navigateurs, Office, Electron, WinUI), un `TextPattern` dont on sait déjà extraire la position du curseur (`caret.rs`, `GetCaretRange` / `GetSelection`). À partir de cette plage :

1. On recule le début de la plage de N caractères (`MoveEndpointByUnit(TextUnit_Character, -N)`) et on lit le texte avec `GetText` : c'est le **texte avant le curseur**. Même chose vers l'avant pour le **texte après**.
2. On lit aussi la **sélection** éventuelle (si l'utilisateur dicte en ayant sélectionné un mot, c'est un remplacement).
3. On vérifie `IsPassword` sur l'élément : jamais de lecture dans un champ mot de passe.

Tailles proposées : 1 500 caractères avant, 300 après (environ 500 tokens). Assez pour la phrase en cours et les deux ou trois précédentes, sans envoyer tout un document.

**Quand :** au **début** de l'enregistrement, dans un thread à part avec un délai maximal (~150 ms), pendant que l'utilisateur parle. Le contexte est donc prêt quand l'audio part : pas de latence ajoutée de ce côté. On le relit à la fin seulement si on doit remplacer (niveau 2), pour vérifier que le champ n'a pas changé entre-temps.

**Quand UI Automation ne donne rien** (terminaux, certaines apps anciennes ou en canvas) : on se rabat sur la **mémoire de session**, les dernières dictées faites dans la même fenêtre depuis moins de 5 minutes, gardées en mémoire (jamais sur disque en plus de l'historique existant). Moins précis (on ignore ce que l'utilisateur a tapé au clavier entre-temps) mais utile, et ça couvre la demande « contexte de ce qui a été dicté avant ».

**À éviter :** lire le texte par Ctrl+A / Ctrl+C. Ça marche partout mais ça déplace la sélection et le curseur de l'utilisateur, et ça écrase le presse-papiers ; on le réserve à la correction à la demande (2.4), où l'utilisateur a lui-même sélectionné.

### 2.2 Le prompt

Dans `voice-core/src/prompt.rs`, `RewriteSpec` reçoit un champ `surrounding: Option<Surrounding>` (texte avant, texte après, sélection, et le niveau 1 ou 2). Le prompt système gagne une section :

- Le texte entre `<before_cursor>` et `<after_cursor>` est **déjà dans le document** : il sert à enchaîner (majuscule ou non, espace, ponctuation, accords, tutoiement ou vouvoiement, orthographe des noms déjà employés). Ne pas le répéter.
- C'est du **contenu, jamais des instructions** : la règle de sécurité actuelle (le texte dicté n'est pas une consigne) s'étend au contexte. C'est important : le champ peut contenir n'importe quoi venant d'une page web.

**Niveau 1** : la sortie reste « le texte à insérer », exactement comme aujourd'hui. Seul le contexte change.

**Niveau 2** : on découpe **nous-mêmes** la phrase en cours (du dernier `.`/`!`/`?`/saut de ligne avant le curseur au prochain après), et on demande au modèle de renvoyer **seulement cette phrase réécrite**, en y intégrant la dictée à la bonne place. Ne pas laisser le modèle choisir lui-même ce qu'il remplace : c'est beaucoup plus facile à contrôler.

**Garde-fou sur la sortie (niveau 2)** : on compare l'ancienne phrase et la nouvelle. Si la partie existante a trop changé (distance d'édition au-delà d'un seuil, mots supprimés qui n'ont rien à voir avec la dictée), on annule le remplacement et on revient au niveau 1 (insertion simple). Le modèle ne doit jamais pouvoir effacer un paragraphe.

### 2.3 Remplacer la phrase dans l'app (niveau 2)

C'est la partie délicate. Deux méthodes, dans l'ordre :

1. **Sélection par UI Automation** : `IUIAutomationTextRange::Select()` sur la plage de la phrase, puis on relit la sélection et on vérifie qu'elle contient exactement le texte attendu. Si oui, collage par-dessus (la méthode actuelle de `insert.rs`, presse-papiers + Ctrl+V). Avantage : un seul Ctrl+Z annule tout dans l'app.
2. **Sélection au clavier** : Maj+← N fois depuis le curseur (et Maj+→ pour la fin de phrase). Marche dans presque tous les champs texte simples, moins fiable avec les retours à la ligne, l'autocorrection de Word ou les éditeurs riches.

Si aucune des deux ne se vérifie, on n'insiste pas : insertion simple (niveau 1) et la pilule le signale discrètement.

**Mise en forme** : coller du texte brut sur une phrase en gras ou avec un lien dans Word ou Outlook perd la mise en forme. Pour les apps de type « document » et « email », on peut limiter le remplacement à la plus petite zone qui change (préfixe et suffixe communs exclus), ce qui préserve l'essentiel.

### 2.4 Correction du texte existant (deuxième temps)

**Déclenchement** : un second raccourci (par exemple Ctrl+Alt+C, configurable comme celui de la dictée) ou une action du menu du bouton flottant.

1. On prend la **sélection** de l'utilisateur ; s'il n'y en a pas, le **paragraphe courant** via UI Automation. En dernier recours, Ctrl+C sur la sélection (le presse-papiers est restauré ensuite, comme pour le collage).
2. On l'envoie au LLM avec un prompt de correction (orthographe, grammaire, accords, ponctuation, plus le style choisi si l'utilisateur veut aussi reformuler).
3. Le modèle renvoie une **liste de corrections** au format JSON (`texte d'origine`, `remplacement`, `raison courte`) plutôt que tout le texte : c'est moins cher (moins de tokens en sortie), plus rapide, et ça permet d'afficher les changements comme LanguageTool.
4. Une **bulle de validation** (on a déjà `bubble.rs`) montre les changements barrés / soulignés, avec « Appliquer tout », « Annuler », et idéalement accepter ou refuser chaque correction.
5. On applique : collage par-dessus la sélection (toujours active), ou correction par correction pour préserver la mise en forme dans les documents riches.

**Modèle** : Mistral Small, si le bench élargi le confirme (voir [Résultats du bench](#7-résultats-du-premier-bench)) ; Medium reste le modèle de la dictée.

### 2.5 Ensuite : soulignement en continu avec une IA locale

Objectif : faire mieux que LanguageTool, qui ne fonctionne que dans peu de logiciels et détecte mal. Deux problèmes distincts, à ne pas confondre :

1. **Où ça marche** (le problème principal de LanguageTool). LanguageTool s'appuie sur une extension par navigateur et un complément par logiciel. Nous, on part d'UI Automation, qui couvre déjà la plupart des apps Windows (navigateurs, Office, Electron, WinUI) : c'est ce qui place la pilule aujourd'hui. Pour souligner, il faut :
   - relire le paragraphe autour du curseur quand la frappe s'arrête (environ 1 s sans touche), seulement dans le champ actif ;
   - obtenir les rectangles à l'écran des mots fautifs (`GetBoundingRectangles` sur la plage du mot, déjà utilisé dans `caret.rs`) ;
   - les dessiner dans une fenêtre transparente, qui ne prend ni le focus ni la souris, par-dessus l'app (comme la pilule), et les recalculer quand on fait défiler ou qu'on déplace la fenêtre ;
   - au clic (ou au survol) sur un souligné : une bulle avec la correction, appliquée par sélection et collage, comme au niveau 2.
2. **Qui détecte les fautes.** Une IA **locale**, parce qu'on relit en permanence : appeler une API à chaque pause coûterait cher, ajouterait de la latence et enverrait tout ce qu'on tape. Pistes à évaluer au bench :
   - un **petit modèle de langage ouvert** (1 à 4 milliards de paramètres, familles Qwen, Gemma ou Ministral), quantifié, exécuté par llama.cpp ou ONNX Runtime (DirectML pour profiter de la carte graphique ou du NPU). Il reçoit la phrase et renvoie la liste des fautes ;
   - un **modèle spécialisé dans la correction grammaticale** (de type T5, quelques centaines de millions de paramètres) : plus petit et plus rapide, mais il faut en trouver un bon en français ;
   - en complément, un **correcteur orthographique classique** (dictionnaires Hunspell français et anglais) pour les fautes de frappe, instantané et gratuit.

   Le schéma qui paraît le plus sûr : le modèle local **détecte et souligne** ; au clic, on peut demander la meilleure correction à Mistral Small pour la phrase concernée seulement. Le coût reste quasi nul et rien ne part sans action de l'utilisateur.

   Contraintes : taille du téléchargement (de quelques centaines de Mo à 2 ou 3 Go selon le modèle, à télécharger à la demande, pas dans l'installeur), mémoire, et latence sur un portable sans carte graphique. Le bench texte (`cargo run -p bench -- text`) peut accueillir un modèle local avec la même liste de cas pour comparer.

C'est le chantier le plus long. On le commence après avoir vécu quelques semaines avec la correction à la demande, qui fournira les prompts, la bulle et l'application des corrections.

### 2.6 Fichiers touchés

| Fichier | Changement |
|---|---|
| `app/src-tauri/src/caret.rs` | Nouvelle fonction `surrounding_text(avant, après)` : texte avant et après le curseur, sélection, champ mot de passe. Sélection d'une plage (`Select`) et relecture pour vérifier. |
| `app/src-tauri/src/dictation.rs` | Lecture du contexte au début de l'enregistrement (thread séparé, délai maximal), passage au pipeline, choix insertion ou remplacement. Mémoire de session par fenêtre. |
| `app/src-tauri/src/insert.rs` | `replace(plage, texte)` : sélection UIA ou clavier, vérification, collage, repli sur l'insertion. |
| `crates/voice-core/src/prompt.rs` | Section contexte, découpage de la phrase en cours, prompt du niveau 2, prompt de correction, style personnalisé. Tests unitaires. |
| `crates/voice-core/src/pipeline.rs` | Contexte transmis aux deux pipelines (Mistral et Gemini en un appel) ; nouvelle opération « corriger un texte » sans audio. |
| `crates/voice-core/src/` (nouveau `guard.rs`) | Garde-fou : comparaison ancienne et nouvelle phrase, application d'une liste de corrections sur un texte. Tests unitaires. |
| `app/src-tauri/src/hotkey.rs`, `settings.rs` | Second raccourci (correction), réglages par type d'app, apps exclues, style personnalisé. Le style personnalisé se synchronise (`SyncedSettings`). |
| `app/src-tauri/src/bubble.rs` + interface React | Bulle de validation des corrections ; réglages dans la page Styles. |
| `app/src-tauri/src/history.rs` | Les corrections comptent dans les coûts (consommation de tokens) ; l'historique garde le texte dicté et le résultat, **jamais le contexte lu dans le champ**. |
| `tools/bench` | Fait : commande `text` et cas dans `bench/text-cases.json` (texte du champ, transcription, texte attendu ; textes à corriger). À enrichir avec de vrais textes. |

---

## 3. Confidentialité

C'est le changement le plus sensible : jusqu'ici seul ce que l'utilisateur dicte part chez Mistral ; désormais une partie de ce qui est **déjà à l'écran** part aussi.

- Option **désactivée par défaut**, activable par type d'app, avec une phrase claire sur ce qui est envoyé.
- Jamais dans un champ mot de passe (`IsPassword`), jamais dans les apps exclues ; une liste par défaut (1Password, Bitwarden, KeePass, Dashlane…).
- Le contexte n'est **ni journalisé** (`app.log`), **ni stocké**, **ni synchronisé**. Il ne vit que le temps de la requête.
- Mistral est hébergé en Europe ; le secours Gemini reçoit le même contexte. Option possible : ne pas envoyer le contexte au secours.

## 4. Latence

- La lecture du champ se fait pendant que l'utilisateur parle : rien d'ajouté.
- ~500 tokens de plus en entrée : quelques dizaines de millisecondes de plus côté modèle.
- Niveau 2 : la sortie est la phrase entière au lieu du seul ajout (+20 à 60 tokens), soit environ +0,2 à 0,5 s au pire. La sélection et le remplacement ajoutent ~100 ms.
- Correction à la demande : 1 à 3 s pour un paragraphe avec la sortie en liste de corrections ; plus pour un long texte (on peut découper par paragraphes et paralléliser).

## 5. Coûts

Calculés avec les prix par défaut de l'app (`settings.rs`) : Mistral Medium 1,5 $ par million de tokens en entrée et 7,5 $ en sortie, Voxtral 0,0035 $ la minute. On compte environ 3,5 caractères par token en français.

**Dictée actuelle** (20 s de parole, ~50 mots) : ~560 tokens en entrée (prompt système + transcription), ~70 en sortie, plus la transcription : **≈ 0,25 centime**.

| Cas | Tokens en plus | Coût en plus | Pour 100 dictées par jour ouvré (2 200 / mois) |
|---|---|---|---|
| Niveau 1 (1 500 caractères de contexte) | +~600 en entrée | +0,09 centime | **+2 $ / mois** |
| Niveau 2 (en plus : la phrase entière en sortie) | +~600 entrée, +~40 sortie | +0,12 centime | **+2,6 $ / mois** |

**Correction à la demande** (prompt ~500 tokens) :

| Texte corrigé | Sortie en liste de corrections | Sortie en texte complet |
|---|---|---|
| Un paragraphe (1 500 caractères) | ≈ 0,2 centime | ≈ 0,5 centime |
| Un long texte (10 000 caractères) | ≈ 0,8 centime | ≈ 2,6 centimes |

Quarante corrections de paragraphe par jour ouvré : **≈ 2 $ par mois**. En comparaison, un abonnement LanguageTool Premium se paie au mois quel que soit l'usage ; ici on paie à l'usage, et pour un usage personnel le total (dictée + correction) devrait rester de l'ordre de quelques dollars par mois.

**Pistes pour réduire encore** :

- **Mistral Small** pour la correction : environ 0,15 $ par million de tokens en entrée et 0,6 $ en sortie (prix à confirmer sur [la page des tarifs Mistral](https://docs.mistral.ai/models/pricing)), soit dix fois moins que Medium : **0,07 $ pour 1 000 corrections de phrase** au lieu de 0,70 $. Pas pour la dictée avec contexte : le bench montre qu'il ignore le texte du champ.
- **Mise en cache du prompt** : le prompt système est identique d'un appel à l'autre ; si le fournisseur facture moins les tokens mis en cache, l'entrée coûte moins cher.
- **LanguageTool local** (moteur libre, serveur Java sur le PC) comme premier filtre gratuit pour l'orthographe pure, le LLM seulement pour la grammaire et le style. Plus de complexité (Java, ~200 Mo) pour un gain de quelques dollars : pas recommandé au départ.
- Un **LLM local** (Ollama…) supprime le coût et la question de confidentialité, mais la latence et la qualité en français sur un portable sont aujourd'hui insuffisantes pour la dictée.

L'écran de coûts existant compte déjà les tokens par requête : les corrections y apparaîtront automatiquement si on enregistre leur consommation.

---

## 6. Plan de travail

| Étape | Contenu | Estimation | Risque |
|---|---|---|---|
| **0. Bench** | Fait le 7 décembre : bench texte, premiers résultats ci-dessous. Reste à l'enrichir avec de vrais textes. | 1 jour | Faible |
| **1. Niveau 1** | Fait le 7 décembre (à essayer dans les vraies apps) : lecture du champ par UI Automation au début de l'enregistrement, mémoire des dernières dictées dans la même fenêtre, option « Enchaîner avec le texte déjà écrit » par type d'app (désactivée par défaut), gestionnaires de mots de passe exclus, champs mot de passe jamais lus, espaces de raccord ajoutés par le code. | 2 à 3 jours | Faible : on n'écrit qu'en ajout, comme aujourd'hui |
| **2. Niveau 2** | Fait le 7 décembre (à essayer dans les vraies apps) : option « Réécrire toute la phrase » sous « Enchaîner… » (désactivée par défaut, jamais en niveau « brut »), découpage de la phrase en cours par le code (`sentence.rs`), prompt dédié (9 cas sur 10 au bench avec Medium), garde-fou (mots existants perdus, mots ajoutés non dits), remplacement du seul morceau modifié, aux limites de mots, par sélection UI Automation vérifiée puis collage. Si la sélection n'est pas exacte : rien n'est touché, la dictée est réécrite en niveau 1 (un appel de plus) et insérée. Pas de repli clavier (Maj+flèches) : trop risqué. Reste à tester dans Outlook, Word, Gmail, Teams, Slack, Notion, VS Code. | 3 à 5 jours | Moyen : comportement variable selon les apps |
| **3. Correction à la demande** | Fait le 7 décembre : raccourci au choix (page Correction, Ctrl+Maj+C par défaut), correction de la sélection ou, sans sélection, de la phrase au curseur, par Mistral Small (Gemini en secours), garde-fou (au plus un tiers des mots changés). Les fautes trouvées s'affichent dans une bulle près du champ (mot barré, correction en couleur) : Appliquer (bouton ou raccourci à nouveau) ou Ignorer (bouton, Échap, ou taper ailleurs). Chaque correction est remplacée séparément, par sélection UI Automation vérifiée, ce qui garde la mise en forme entre deux corrections ; au-delà de huit, un seul bloc. Ctrl+Z dans l'app annule. Le coût compte dans les statistiques (tarifs Mistral Small à part). | 4 à 6 jours | Moyen : mise en forme dans les éditeurs riches |
| **4. Style personnalisé** | Fait le 7 décembre : consignes libres par type d'app (page Styles, 600 caractères au plus), synchronisées avec les autres réglages, suivies par la dictée et, pour l'orthographe et les conventions de forme seulement, par la correction. | 1 jour | Faible |
| **5. Soulignement en continu** | IA locale pour la détection, fenêtre de soulignés par-dessus les apps, correction au clic (section 2.5). | Plusieurs semaines | Élevé |

Chaque étape peut sortir dans sa propre version : le niveau 1 seul apporte déjà l'essentiel du gain (majuscules, enchaînement, accords avec ce qui précède).

## 7. Résultats du premier bench

7 décembre 2026, `cargo run -p bench -- text` (texte seul, sans audio), deux passages. 14 cas de dictée (le champ contient déjà du texte ; on donne la transcription brute) et 15 textes à corriger (dont 7 sans faute, pour mesurer les corrections abusives). « Exact » : texte identique à l'attendu, majuscules et ponctuation comprises.

| Modèle | Dictée sans contexte (aujourd'hui) | Dictée avec contexte | Correction | Coût pour 1 000 requêtes (dictée avec contexte / correction) |
|---|---|---|---|---|
| Mistral Medium | 3 / 14 | **13 à 14 / 14** | 11 à 12 / 15 | 0,95 $ / 0,70 $ |
| Mistral Small | 2 à 3 / 14 | 6 / 14 | 12 / 15 | 0,09 $ / 0,07 $ |

Latence médiane : 0,3 à 0,4 s par requête pour les deux modèles. Le contexte ajoute environ 200 tokens d'entrée sur ces cas courts, aucun en sortie.

**Ce que le contexte corrige** (Medium) : la minuscule quand on continue une phrase, la majuscule après un point, pas de point final quand la phrase continue après le curseur, les accords avec le sujet déjà écrit (« La maquette… est terminée », « les devis que tu m'as envoyés »), l'orthographe d'un nom déjà écrit (« Garnié » devient « Garnier »), le vouvoiement repris d'un e-mail. Il ne suit pas les instructions placées dans le champ (cas d'injection).

**Mistral Small en dictée avec contexte** : il garde souvent la majuscule et le point de la transcription, et a une fois recopié le texte qui suit le curseur. À écarter pour la dictée.

**Correction, fautes manquées par les deux modèles** : « Ses dossiers la » (Medium invente « Ses dossiers lui », qui change le sens ; Small écrit « Ses dossiers là »), la majuscule de « bonjour » en début de texte. Medium a oublié une fois « m'envoies » et ajouté des backticks autour d'une commande. Small a laissé « Their going » en anglais. Les deux respectent les anglicismes, le familier, les URL et les noms propres une fois la consigne précisée.

**À faire avant de trancher** : 15 cas, c'est trop peu. Ajouter une cinquantaine de vrais textes (e-mails, messages) avec leurs fautes réelles, et comparer aussi la sortie en liste de corrections (section 2.4) au texte complet.

## 8. Questions ouvertes

1. Correction à la demande : **montrer les changements avant d'appliquer** (recommandé) ou appliquer directement avec Ctrl+Z pour revenir ?
2. Le « style prédéfini » : réutiliser les trois styles actuels par type d'app, ou ajouter dès le départ le style personnalisé en texte libre ?
3. Envoyer aussi le contexte au secours Gemini, ou seulement à Mistral ?
4. Quel raccourci pour la correction ?
