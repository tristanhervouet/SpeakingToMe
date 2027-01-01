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

- Glisser vers la gauche depuis ⌫ pour sélectionner et effacer des mots.
- Recherche d'emojis, couleurs de peau.
- Mode à une main, et tablette ou paysage (clavier séparé en deux).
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

1. **Lire** : un bouton presse-papiers ouvre un panneau avec les derniers éléments, les épinglés, les dossiers et la recherche. Toucher un élément l'écrit dans le champ.
2. **Écrire** : ce qui est copié sur le téléphone rejoint WinPaste, si vous l'activez.
3. **Images**, dans les applications qui les acceptent.

**Précautions**
- WinPaste garde parfois des données sensibles : panneau masqué dans les champs de mot de passe, base chiffrée sur le téléphone, désactivé par défaut.
- Android ne laisse lire le presse-papiers qu'au clavier actif ou à l'application affichée. Seul ce qui est copié pendant que notre clavier est choisi pourra donc être capturé.
- Le téléphone écrit son propre fichier, comme chaque PC, et ne modifie jamais ceux des autres.
- Le format de WinPaste est à la version 2. Un test commun aux deux projets évitera d'en casser la lecture.

## 4. Ordre et durée

Durée de développement de ma part, essais sur émulateur compris. Vos essais au quotidien entre deux phases comptent davantage dans le calendrier.

| Phase | Mon travail | Ensuite |
|---|---|---|
| 1. Clavier de base | 1 à 2 heures | Quelques jours d'usage réel |
| 2. Suggestions | Quelques heures, puis des réglages | 1 à 2 semaines d'usage, c'est là que tout se règle |
| 3. Finition | Quelques heures | Selon vos retours |
| 4. Play Store | 1 à 2 heures | 14 jours de test, puis l'examen de Google |
| 5. WinPaste | Quelques heures | Quelques jours d'usage |

La phase 5 ne dépend ni de la 3 ni de la 4 : elle peut passer avant.

## 5. Le code

| Fichier | Rôle |
|---|---|
| `Layouts.kt` | Les dispositions : de simples données, testées sans téléphone |
| `KeysView.kt` | Dessin des touches et gestes |
| `EmojiPanel.kt` | Les emojis |
| `VoiceKeyboardService.kt` | Le lien avec Android : écrire, majuscules, dictée |
| `crates/suggest` (phase 2) | Le moteur de suggestions, en Rust |
| `ClipboardPanel.kt`, `crates/stm-sync` (phase 5) | WinPaste |

## 6. Risques

| Risque | Réponse |
|---|---|
| La correction agace | Prudente par défaut, réversible, désactivable |
| Licence d'une liste de mots | Vérifiée avant intégration ; sinon, une autre liste |
| Champs capricieux (Google Docs, pages web) | Une liste d'applications essayées à chaque version |
| Refus du Play Store | La version GitHub continue ; les applications bancaires s'ouvrent déjà quand l'accessibilité est désactivée |
| Une banque durcit son contrôle | La version Play Store devient alors la vraie réponse |
