# Plan : le clavier complet Speaking To Me (Android)

Écrit le 31 décembre 2026. Il remplace l'« option B » de [PLAN-ANDROID.md](PLAN-ANDROID.md).

## 1. Pourquoi, et ce qu'on veut

La bulle flottante a besoin du service d'accessibilité d'Android. Certaines applications bancaires refusent de s'ouvrir tant qu'il est activé par une application installée hors du Play Store. Un clavier n'en a pas besoin : il écrit dans le champ par le mécanisme prévu par Android.

Le but est un clavier qu'on garde toute la journée, sans revenir à Gboard :

1. **la dictée d'abord** : un grand micro toujours visible ;
2. **une frappe agréable**, avec les habitudes de Gboard ;
3. **des suggestions et une correction** correctes en français et en anglais ;
4. **le presse-papiers de WinPaste**, à la fin.

**Décisions prises**

| Sujet | Choix |
|---|---|
| Base | Notre propre code Kotlin, dans l'application actuelle. Pas de HeliBoard (GPL-3.0) ni de FlorisBoard (pas de suggestions). |
| Écriture en glissant le doigt | Non. |
| Gboard | Un modèle pour le confort et les gestes. L'apparence reste la nôtre (thème Aurora). |
| Bulle | Gardée dans la version GitHub, pour ceux qui la veulent ; absente de la version Play Store. |
| Vie privée | Aucune frappe n'est envoyée ni écrite dans un journal. Rien n'est appris dans les mots de passe ni en navigation privée. |

## 2. L'écran

```
┌──────────────────────────────────────────────┐
│ ⌨  FR   (        🎤  Dicter          )   Aa✓ │  barre du haut
├──────────────────────────────────────────────┤
│  1   2   3   4   5   6   7   8   9   0       │  chiffres (option)
│  a   z   e   r   t   y   u   i   o   p       │
│  q   s   d   f   g   h   j   k   l   m       │
│  ⇧    w   x   c   v   b   n   '     ⌫        │
│ ?123   ,   ☺   [     espace     ]   .    ↵   │
└──────────────────────────────────────────────┘
```

- **Pendant la dictée** (depuis la version 0.12.0), un panneau couvre tout le clavier : les barres du logo suivent la voix et s'étendent vers les côtés. ✓, ou un appui n'importe où, termine ; ✕ annule.
- **À la phase 2**, la barre montre trois suggestions pendant la frappe, et le micro se réduit à un bouton rond. Il revient en grand dès que le curseur n'est plus dans un mot.

## 3. Les phases

### Phase 1 : le clavier de base

| Fonction | Détail |
|---|---|
| Dispositions | AZERTY, QWERTY, QWERTZ : on coche celles qu'on garde, et un glissement sur la barre d'espace passe de l'une à l'autre (0.12.0). Au départ, celle de la langue du téléphone |
| Majuscules | Début de phrase automatique, une touche = une lettre, deux touches = verrouillage |
| Accents | Appui long, puis glisser vers la variante |
| Symboles | Deux pages, retour aux lettres après l'espace |
| Champs spéciaux | Pavé pour les nombres et le téléphone, `@` pour les e-mails, `/` pour les adresses web |
| Espace | Maintenir puis glisser déplace le curseur (glisser suffit avec une seule disposition) ; deux espaces = point ; appui long = choix du clavier |
| Effacer | Répétition, puis mot par mot si on garde le doigt |
| Entrée | Envoyer, rechercher, suivant… selon l'application |
| Emojis | Par catégories, avec les récents |
| Frappe rapide | Deux doigts en même temps ne perdent pas de lettre |
| Réglages | Page « Clavier » de l'application ; une recherche couvre tous les réglages (0.12.0) |
| Dictée | Tout ce qui existe : hors ligne, commandes, raccourcis, correction, noms à apprendre |

**Terminé quand** : vous l'utilisez une journée entière avec l'accessibilité désactivée, et votre application bancaire s'ouvre.

### Phase 2 : suggestions et correction

**Comment font les claviers libres.** HeliBoard descend du clavier d'Android (AOSP LatinIME, Apache 2.0). Son moteur combine :
- un **dictionnaire de mots avec leur fréquence**, rangé en arbre pour chercher vite ;
- la **proximité des touches** : taper `n` au lieu de `b` coûte moins cher que `p` au lieu de `a` ;
- les **paires de mots** fréquentes, pour proposer le mot suivant ;
- un **dictionnaire personnel** qui apprend les mots de l'utilisateur.

**Ce qu'on fait.** Le même principe, écrit par nous en Rust dans le moteur commun, donc testable sur PC. On étudie les idées ; aucun code GPL n'est copié.

1. Listes de mots françaises et anglaises avec fréquences. **La licence de chaque liste est vérifiée avant de l'intégrer** et citée dans l'application.
2. Recherche : début de mot, puis fautes proches (touche voisine, lettre oubliée, doublée, inversée, accent manquant).
3. Trois suggestions dans la barre. Le mot du milieu est celui qui sera écrit.
4. Correction à l'espace, **seulement si le moteur est sûr**. Effacer juste après rend ce qui était tapé, et ce mot n'est plus corrigé.
5. Français et anglais ensemble : la langue des derniers mots pèse plus.
6. Spécificités du français : `c'est`, `aujourd'hui`, `qu'il`, `ca` → `ça`.
7. Le dictionnaire de Speaking To Me et les noms appris servent aussi à la frappe.
8. Les mots appris restent sur le téléphone et s'effacent d'un bouton.

**Mesures**, sur un jeu de fautes de frappe en français et en anglais :

| Mesure | Objectif |
|---|---|
| Temps de réponse par touche | moins de 10 ms |
| Le bon mot est dans les trois suggestions | plus de 85 % |
| Mot juste remplacé à tort | moins de 1 % |

La dernière est la plus importante : une correction abusive agace plus qu'une faute oubliée.

**Mesuré le 31 décembre 2026** (version 0.11.0, 600 phrases par langue tenues à l'écart du dictionnaire, une faute simulée par mot ; `cargo test -p suggest --release -- --nocapture`) :

| | Français | Anglais |
|---|---|---|
| Bon mot dans les trois suggestions | 96 % | 95 % |
| Faute corrigée toute seule | 85 % | 85 % |
| Faute remplacée par un autre mot | 4,5 % | 3,6 % |
| Mot juste modifié à tort | 0,20 % | 0,07 % |
| Temps moyen, sur PC | 1,2 ms | 1,0 ms |

Sources : listes de mots d'AOSP (Apache 2.0) et phrases de Tatoeba (CC BY 2.0 FR), citées dans les Réglages. Les dictionnaires se reconstruisent avec `tools/dict/build.py`. Le micro revient en grand 2,5 secondes après le dernier mot, et non dès l'espace, pour que la barre ne clignote pas.

**Limite honnête** : Gboard s'appuie sur des modèles entraînés sur d'énormes volumes. Le nôtre sera utile, pas équivalent. Le bouton « Aa✓ » corrige ensuite la phrase entière avec Mistral.

### Phase 3 : confort et finition

Fait dans la version 0.15.0 :

- **Glisser vers la gauche depuis ⌫** sélectionne des mots, effacés quand le doigt se lève ; revenir sur la touche annule. Un appui bref n'efface donc qu'en relevant le doigt, ou après 0,17 seconde.
- **Recherche d'emojis**, en français et en anglais à la fois. Noms d'Unicode CLDR (licence Unicode v3), préparés par `tools/emoji/build.py`.
- **Couleurs de peau** : appui long sur un emoji ; la couleur choisie sert ensuite partout.
- **Mode à une main** : maintenir Entrée, ou dans les réglages ; à gauche ou à droite.
- **Corriger (Aa✓)** : la correction s'affiche sur le grand bouton, un appui l'applique ; ✕ à la place de Aa✓ l'abandonne. Le nombre de mots corrigés n'est plus limité : seule une réponse qui n'est plus le même texte est refusée (plus de 60 % des lettres changées).
- **Suggestions adaptatives** : cinq mots s'ils sont courts, sinon trois, en lettres de 17 à 13 points selon la place ; micro et Aa✓ plus petits à côté.
- **GIF** : recherche au-dessus, trois lignes sans le clavier ; la flèche de retour range les touches et garde la recherche. Ouverts pendant l'écriture, ils cherchent d'après la phrase (quatre mots au plus, réglable ; jamais dans les champs protégés).
- **Presse-papiers** : la même barre de recherche que les GIF, en haut ; la flèche range les touches et garde ce qui est trouvé.
- **Réglages refaits** : chaque page est une liste de sections (icône, nom, état actuel), ouvertes une par une. Les explications sont derrière un « i », dans une bulle. Interrupteurs à droite, contours visibles dans le thème clair. La recherche lit aussi les sections fermées et les bulles.
- **Une seule entrée** dans le choix du clavier : l'entrée « saisie vocale », que d'autres claviers pouvaient ouvrir par leur micro, est retirée.
- **Correcteur orthographique d'Android** (`SpellService`), en français et en anglais à la fois. Celui du téléphone suit la langue du système, sans regarder le clavier : sur un téléphone en anglais, il souligne le français. L'utilisateur choisit le nôtre dans les réglages d'Android. Sur nos textes d'essai : 11 mots justes soulignés sur 8 298, et 97 % des fautes trouvées.

À faire :

- Tablette et paysage : clavier séparé en deux.
- Lecture d'écran TalkBack : chaque touche annoncée.
- Autres dispositions : espagnol, italien, portugais, polonais, néerlandais. Japonais, chinois et arabe restent en dictée seulement.
- Vitesse d'ouverture et mémoire mesurées sur votre téléphone.

### Phase 4 : le Play Store

Deux versions depuis le même code :

| | GitHub | Play Store |
|---|---|---|
| Bulle et accessibilité | Oui | **Non** |
| Mise à jour | Par l'application | Par le Play Store |
| Synchro Google Drive | Accès actuel | **À revoir**, voir ci-dessous |

À préparer : compte développeur (25 $), page de confidentialité, déclaration sur les données (l'audio part chez Microsoft, Mistral ou Google selon la clé), captures d'écran, et **12 testeurs pendant 14 jours** pour un nouveau compte personnel.

**Point à régler : Google Drive.** L'application demande aujourd'hui l'accès à tout le Drive. Pour une application publique, Google soumet cet accès à une vérification poussée. Pistes : faire choisir le dossier par l'utilisateur, ou retirer la synchro de la première version Play Store.

Votre compte développeur, le paiement et l'envoi final restent entre vos mains.

### Phase 5 : le presse-papiers WinPaste

**Ce qui aide.** WinPaste synchronise déjà un dossier chiffré (`WinPaste-Sync`), avec la même méthode que Speaking To Me : XChaCha20-Poly1305, clé tirée d'une phrase secrète par Argon2. Notre code de lecture et de connexion à Drive peut servir aux deux.

Étapes 1 et 2 faites dans la version 0.13.0 (textes seulement).

1. **Lire** : un bouton presse-papiers ouvre un panneau avec les derniers éléments, les épinglés, les dossiers et la recherche. Toucher un élément l'écrit dans le champ.
2. **Écrire** : ce qui est copié sur le téléphone rejoint WinPaste, sauf si vous le décochez. Le fichier du téléphone est une boîte d'envoi : un texte en sort dès qu'un PC l'a pris, ou après 20 jours.
3. **Actions**, les mêmes que sur le PC : ouvrir en grand, copier, partager, épingler, ranger, modifier, supprimer. Faites dans la version 0.13.0. Créer ou renommer un dossier se fait encore sur le PC.
4. **Images** : affichées, collées, copiées, partagées, épinglées et rangées depuis la version 0.15.0. L'application les reçoit par `commitContent` ; si elle n'en prend pas, le clavier propose de partager. Une image vue reste sur le téléphone, chiffrée (150 Mo au plus). En connexion mobile, elle n'est chargée que si on la touche. Les images copiées **sur le téléphone** ne partent pas encore vers les PC.

**Précautions**
- WinPaste garde parfois des données sensibles : panneau masqué dans les champs de mot de passe, base chiffrée sur le téléphone, désactivé par défaut.
- Android ne laisse lire le presse-papiers qu'au clavier actif ou à l'application affichée. Seul ce qui est copié pendant que notre clavier est choisi pourra donc être capturé.
- Le téléphone écrit son propre fichier, comme chaque PC, et n'écrit jamais dans ceux des autres.
- Ce qu'on change sur le téléphone (épingler, ranger, modifier, supprimer) est gardé comme un changement, puis appliqué à la version la plus récente du texte : rien d'ancien ne revient.
- Le format de WinPaste est à la version 2. Un test commun aux deux projets évitera d'en casser la lecture.

### Phase 6 : les GIF

Écrite dans la version 0.15.0. Essayée avec la clé de test de KLIPY : GIF du moment, recherche, envoi du lien.

- **Source : KLIPY.** L'API de Tenor a fermé le 30 juin 2026. Giphy fait payer sa clé de production, à un prix non publié. KLIPY donne une clé de test (100 demandes par heure), puis une clé de production sans limite, sur demande. Ses pages n'indiquent pas de prix : à confirmer avec eux.
- **Insertion.** Le GIF part dans la conversation par `commitContent`. Si l'application n'en prend pas, un appui écrit le lien.
- **Clé.** Une seule pour toute l'application, comme KLIPY le prévoit : `KLIPY_KEY` dans `~/.gradle/gradle.properties`, jamais dans le dépôt, ajoutée à la compilation. Sans elle, pas de GIF. La clé de test (100 demandes par heure) est partagée par tous : il faudra la clé de production avant de publier largement. Aucune source actuelle sans clé ne convient : Openverse permet 10 recherches par jour, GifCities n'a que des GIF des années 90, et lire la page de Google Images serait fragile.
- **Vie privée.** La recherche part chez KLIPY, sans identifiant du téléphone. Le filtre de contenu est actif.
- **Règles de KLIPY** : « Search KLIPY » dans la recherche, résultats dans l'ordre reçu, pas de mélange avec un autre fournisseur, aucune copie gardée. Les aperçus restent en mémoire ; le GIF envoyé est un fichier temporaire, effacé à la première ouverture du clavier après une heure. **À leur faire confirmer** en demandant la clé de production : ce fichier temporaire, et le prix.

### Phase 7 : de meilleures suggestions

**Fait dans la version 0.13.0** (points 1 à 3) :

1. **Vos mots fréquents** montent dans les propositions, même s'ils sont déjà au dictionnaire. Une habitude compte moitié moins après 60 jours ; un mot inconnu appris reste connu.
2. **Vos enchaînements** : ce que vous écrivez après un mot, ou après deux, est proposé ensuite.
3. **Vos choix** : un mot touché dans la barre compte double ; une correction annulée n'est plus jamais refaite.

Mesuré le 1er janvier 2027 (`measures_habits`), touches économisées sans puis avec apprentissage :

| Phrases tapées | Français | Anglais |
|---|---|---|
| Une sur trois est une phrase habituelle | 37,8 → 49,8 % | 36,6 → 49,5 % |
| Sans rapport entre elles | 38,6 → 38,4 % | 37,6 → 37,8 % |

Les mots justes modifiés à tort n'augmentent pas. Le premier cas est simulé, avec des phrases répétées à l'identique : le gain réel se situera entre les deux. Un mot souvent proposé et jamais choisi ne descend pas encore, faute de moyen sûr de savoir s'il a été vu.

À faire, du plus utile au plus incertain :

4. **Vos frappes.** Apprendre où vos doigts tombent vraiment sur chaque touche, pour mieux deviner la lettre voulue.
5. **Un meilleur dictionnaire.** Suites de trois mots, formes conjuguées et langage courant, avec la licence de chaque source vérifiée.
6. **Accords et contexte** (« les maison » → « les maisons »). À essayer : un petit modèle de langue sur le téléphone, retenu seulement s'il répond en moins de 10 ms par touche et reste léger.
7. **Partir de l'existant**, si vous le voulez : apprendre vos mots depuis les dictées, qui sont déjà votre façon d'écrire.

**Mesurer avant de garder.** Même jeu de phrases qu'à la phase 2, plus un jeu qui simule un utilisateur avec ses habitudes. On compte surtout les **touches économisées** ; les mots justes modifiés à tort restent sous 0,2 %.

**Vie privée.** Tout reste sur le téléphone. Rien n'est appris dans les mots de passe ni en navigation privée, et le bouton « Oublier les mots appris » efface tout.

### Phase 8 : les styles du clavier

Faite dans la version 0.14.0.

- **Trois couleurs** : clair, **gris foncé** et **noir**. Le noir pur économise un peu la batterie sur les écrans OLED.
- **Mode nuit** : « Comme le téléphone » (par défaut), « Toujours clair » ou « Toujours sombre ». On choisit à part lequel des deux styles sombres sert.
- **Partout pareil** : touches, barre, panneau de dictée, emojis, presse-papiers et menus. Les vues du clavier sont créées avec leur propre thème (`Look.kt`, `looks.xml`) : ajouter un style revient à ajouter quatre couleurs.
- **Aperçu** dans la page Clavier des réglages, et changement visible sans relancer le clavier.
- **Lisibilité** : contraste d'au moins 7 pour le texte des touches, dans chaque style.

## 4. Ordre et durée

Durée de développement de ma part, essais sur émulateur compris. Vos essais au quotidien entre deux phases comptent davantage dans le calendrier.

| Phase | Mon travail | Ensuite |
|---|---|---|
| 1. Clavier de base | 1 à 2 heures | Quelques jours d'usage réel |
| 2. Suggestions | Quelques heures, puis des réglages | 1 à 2 semaines d'usage, c'est là que tout se règle |
| 3. Finition | Quelques heures | Selon vos retours |
| 4. Play Store | 1 à 2 heures | 14 jours de test, puis l'examen de Google |
| 5. WinPaste | Quelques heures | Quelques jours d'usage |
| 6. GIF | 1 à 2 heures, avec les images de WinPaste | Le choix du fournisseur vous revient |
| 7. Meilleures suggestions | 1 à 2 heures pour les points 1 à 3, le reste selon les mesures | 1 à 2 semaines d'usage |
| 8. Styles du clavier | 1 heure environ | Selon vos goûts |

La phase 5 ne dépend ni de la 3 ni de la 4 : elle peut passer avant.

## 5. Le code

| Fichier | Rôle |
|---|---|
| `Layouts.kt` | Les dispositions : de simples données, testées sans téléphone |
| `Look.kt` | Le style : clair, gris foncé ou noir |
| `KeysView.kt` | Dessin des touches et gestes |
| `EmojiPanel.kt`, `EmojiSearch.kt` | Les emojis et leur recherche |
| `Finder.kt` | Ce qu'ont en commun les panneaux où l'on cherche |
| `Hub.kt`, `Info.kt` | Les sections des réglages et leurs explications |
| `GifPanel.kt`, `Gifs.kt` | Les GIF de KLIPY |
| `SpellService.kt` | Le correcteur orthographique d'Android |
| `Shared.kt` | Les images données aux autres applications |
| `VoiceKeyboardService.kt` | Le lien avec Android : écrire, majuscules, dictée |
| `crates/suggest` (phase 2) | Le moteur de suggestions, en Rust |
| `ClipPanel.kt`, `Clips.kt`, `crates/stm-sync` (phase 5) | WinPaste |

## 6. Risques

| Risque | Réponse |
|---|---|
| La correction agace | Prudente par défaut, réversible, désactivable |
| Licence d'une liste de mots | Vérifiée avant intégration ; sinon, une autre liste |
| Champs capricieux (Google Docs, pages web) | Une liste d'applications essayées à chaque version |
| Refus du Play Store | La version GitHub continue ; les applications bancaires s'ouvrent déjà quand l'accessibilité est désactivée |
| Une banque durcit son contrôle | La version Play Store devient alors la vraie réponse |
