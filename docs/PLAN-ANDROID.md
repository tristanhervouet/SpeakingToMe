# Version Android (clavier) : plan de portage

État au 16 décembre 2026, d'après la version Windows 1.6.0. Ce document passe en revue chaque fonctionnalité de Windows, dit comment elle se transpose dans un clavier Android (un IME, `InputMethodService`), et propose un ordre de construction.

## En bref

- **Le cœur est déjà portable.** `crates/voice-core` n'a aucune dépendance à Windows : encodage audio, découpe des silences, fournisseurs (MAI-Transcribe, Voxtral, Mistral, Gemini), prompts, commandes vocales, dictionnaire, phrase autour du curseur (`sentence.rs`), découpage d'une correction en changements. Il se compile pour Android tel quel (cible `aarch64-linux-android`) et s'expose à Kotlin par UniFFI.
- **Mais une partie de la logique est restée dans l'app Windows.** La construction des pipelines et l'ordre de secours (`dictation.rs::build_pipelines`), la traduction des réglages en `DictationSettings`, l'enchaînement après la réponse (refus de la phrase réécrite, nouvelle réécriture en secours, espaces autour du texte), le flux de correction, l'historique et les statistiques (`db.rs`, `history.rs`), le chiffrement de la synchro (`sync.rs`). Il faut d'abord **sortir ça dans une crate partagée**, sinon les deux versions divergeront.
- **Android est plus simple que Windows là où Windows était le plus fragile.** Un clavier reçoit une `InputConnection` vers le champ : lire le texte autour du curseur, sélectionner une plage et la remplacer sont des appels directs, fiables dans toutes les apps. Fini le presse-papiers + Ctrl+V, la restauration du presse-papiers, les champs que UI Automation lit mal, les apps lancées en administrateur.
- **Ce qu'on perd** : on ne sait plus quel site est ouvert dans le navigateur (pas de titre de fenêtre), l'effet de surbrillance sur le texte inséré n'est pas faisable dans une autre app, et la synchro par dossier OneDrive/Drive est moins directe.
- **La vraie décision est la partie clavier.** La version Windows n'a pas de clavier : elle se greffe sur le clavier physique. Sur Android, notre IME *remplace* le clavier. Deux options : un **clavier orienté voix** (micro, espace, effacer, entrée, ponctuation, bouton pour revenir au clavier habituel) ou un **clavier complet** (lettres, majuscules, symboles, suggestions). Recommandation : le clavier orienté voix d'abord, le clavier complet ensuite si l'usage le justifie (voir [§4](#4-la-partie-clavier)).

---

## 1. Architecture proposée

```
crates/voice-core      (inchangé : fournisseurs, prompts, phrase, commandes…)
crates/stm-engine      (nouveau, partagé Windows + Android)
    réglages de dictée, construction des pipelines et secours,
    session de dictée (champ → audio → Insert | Replace),
    correction (prompt → contrôle → changements),
    SQLite : dictionnaire, règles d'app, historique, stats, coûts,
    chiffrement + fusion de la synchro (sans les accès fichiers)
crates/stm-ffi         (nouveau : façade UniFFI, cdylib pour Android)
app/                   (Windows : Tauri, utilise stm-engine)
android/               (nouveau : projet Gradle, Kotlin)
    ime/        InputMethodService + vue du clavier
    settings/   activité de réglages (Compose) : clés, styles, dictionnaire, historique…
    audio/      AudioRecord 16 kHz mono
```

### 1.1 L'interface Rust ↔ Kotlin (UniFFI)

L'idée : le Kotlin ne fait que les entrées/sorties propres à Android (micro, champ, écran), toute la logique reste en Rust et est commune aux deux plateformes.

```rust
// Esquisse
#[uniffi::export] fn engine_open(data_dir: String) -> Arc<Engine>;
impl Engine {
    fn set_keys(&self, keys: Keys);                    // lues depuis le Keystore côté Kotlin
    fn settings(&self) -> Settings;  fn save_settings(&self, s: Settings);
    async fn warm(&self);                              // pendant que l'utilisateur parle
    async fn dictate(&self, pcm: Vec<i16>, rate: u32, target: Target) -> Result<Outcome>;
    async fn correct(&self, target: Target) -> Result<Vec<Change>>;
    fn history(&self, query: String, before: Option<i64>) -> Vec<Item>;  fn stats(&self) -> Stats;
    fn dictionary(&self) -> Vec<Entry>; /* … */
}
struct Target { package: String, field_kind: FieldKind, before: String, after: String, selected: String }
enum Outcome { Insert { text: String }, Replace { start: i32, end: i32, old: String, new: String } }
```

`Outcome::Replace` est exactement `sentence::Edit` (positions relatives au curseur). Côté Windows, `dictation.rs::finish` deviendrait un appel à la même `dictate` suivi de `insert::paste` ou `insert::replace`.

### 1.2 Points techniques Rust sur Android

- Compilation avec `cargo-ndk` pour `arm64-v8a` (téléphones) et `x86_64` (émulateur). Edition 2024 et `if let` dans les `match` : demandent une toolchain récente, déjà utilisée.
- `reqwest` 0.13 utilise rustls par défaut ; il faut des certificats racines : `rustls-platform-verifier` (magasin Android) ou `webpki-roots`. À vérifier au premier appel réseau.
- `tokio` : un runtime multi-thread créé une fois dans `Engine`, les fonctions `async` d'UniFFI s'y branchent (fonctionnalité `tokio` d'UniFFI).
- `rusqlite` avec `bundled` compile pour Android : la base SQLite et son schéma peuvent être partagés tels quels.
- `argon2`, `chacha20poly1305` : purs Rust, aucun souci.

---

## 2. Dictée vocale : fonctionnalité par fonctionnalité

| Windows | Fichier | Android | Difficulté |
|---|---|---|---|
| Capture micro (cpal/WASAPI), choix du micro, changement de micro en cours | `audio.rs` | `AudioRecord` en 16 kHz mono, source `VOICE_RECOGNITION` (traitement du bruit adapté à la voix). Le micro est celui du téléphone ou du casque Bluetooth (SCO) ; pas de liste de micros à proposer au départ. On envoie directement du 16 kHz : `downmix`/`resample` deviennent inutiles. | Faible |
| Découpe des silences, refus d'un enregistrement muet | `voice-core::audio` | Identique (`from_capture_trimmed`). | Aucune |
| Maintenir Ctrl gauche pour parler (avec délai de maintien) | `hotkey.rs` | **Maintenir le bouton micro** du clavier. Le délai de maintien sert à distinguer un appui long d'un tap. | Faible |
| Double-tap = mains libres, tap pour finir | `hotkey.rs` | **Tap sur le micro** = mains libres (le geste naturel sur mobile), tap à nouveau pour finir. | Faible |
| Échap annule | `hotkey.rs` | Bouton « annuler » (✕) pendant l'enregistrement, et fermeture du clavier = annulation. | Faible |
| Arrêt automatique après une minute | `dictation.rs` | Identique ; à garder, peut-être plus long. | Aucune |
| Pipeline MAI → Voxtral → Gemini, réécriture Mistral → Gemini, secours | `dictation.rs::build_pipelines`, `voice-core` | Identique, une fois déplacé dans `stm-engine`. | Aucune (après refactor) |
| Connexion ouverte pendant qu'on parle (`warm`) | `dictation.rs` | Identique, appelé au début de l'enregistrement. Encore plus utile sur réseau mobile. | Aucune |
| Langue auto ou forcée, langues favorites, changement rapide | `settings.rs`, bouton flottant | Étiquette de langue sur le clavier (tap pour passer à la suivante), comme le bouton flottant. On peut aussi déclarer des « sous-types » d'IME par langue, mais ce n'est pas nécessaire. | Faible |
| Coller le texte (presse-papiers + Ctrl+V, restauration du presse-papiers, apps administrateur) | `insert.rs` | `InputConnection.commitText()`. Rien d'autre. Plus de presse-papiers, plus de cas « app administrateur ». | **Beaucoup plus simple** |
| Rattacher deux dictées de suite (`join_with_previous`) | `insert.rs` | Inutile : on lit toujours le vrai texte du champ. | — |
| Couper le son pendant la dictée (pause des lecteurs, sourdine des apps, fondus) | `media.rs` | `AudioManager.requestAudioFocus(AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)` : les lecteurs se mettent en pause eux-mêmes et reprennent à la fin. Pas de sourdine par app possible, et pas nécessaire. | **Plus simple** |
| Sons de début et de fin | `media.rs` | Plutôt une vibration courte (haptique), sons en option. | Faible |
| Pilule : écoute, niveau du micro, traitement, erreurs | `pill.rs`, `Pill.tsx` | Dans le clavier lui-même : la zone du clavier montre l'onde du niveau, puis « écriture… », puis l'erreur. | Moyenne (UI) |
| Bouton flottant (taille, transparence, position) | `bubble.rs` | Le clavier *est* le bouton. | — |
| Surbrillance du texte inséré | `flash.rs` | Impossible de dessiner sur une autre app. Abandonné. | — |
| Commandes vocales (« à la ligne », « virgule »…) | `voice-core::commands` | Identique. | Aucune |
| Dictionnaire (termes, remplacements) | `voice-core::dictionary`, `db.rs` | Identique ; écran d'édition dans les réglages. | Faible (UI) |

### 2.1 Type d'app et style par catégorie

Windows reconnaît l'app par son exécutable et, dans un navigateur, le site par le titre de la fenêtre (`context.rs`). Sur Android, le clavier reçoit à chaque champ un `EditorInfo` :

- `packageName` remplace l'exécutable : `com.google.android.gm`, `com.microsoft.office.outlook` → email ; `com.whatsapp`, `org.telegram.messenger`, `com.slack`, `com.discord`, `org.thoughtcrime.securesms` → messagerie ; `com.openai.chatgpt`, `com.anthropic.claude`, `com.google.android.apps.bard` → IA ; `com.google.android.apps.docs.editors.docs`, `com.microsoft.office.word`, `md.obsidian`, `notion.id` → document. Une table à écrire, comme `category_of_exe`.
- **Le site dans le navigateur n'est pas connu** : Chrome ne donne pas l'adresse au clavier. Le type de champ aide un peu : `TYPE_TEXT_VARIATION_EMAIL_SUBJECT`, `TYPE_TEXT_VARIATION_SHORT_MESSAGE`, `TYPE_TEXT_VARIATION_LONG_MESSAGE`, `IME_ACTION_SEND` (→ messagerie). Sinon « autre », et l'utilisateur peut changer la catégorie d'une app, comme sur Windows.
- La liste des apps dans lesquelles on a dicté, et le choix de leur catégorie, se reprennent tels quels (`db::app_seen`).

### 2.2 Dictée qui tient compte du texte déjà écrit

C'est la fonctionnalité qui gagne le plus au portage.

| Windows | Android |
|---|---|
| `caret::text_around` lit 1 500 caractères avant et 300 après par UI Automation, en bornant la plage au champ (navigateurs, Electron) et en la vérifiant | `getTextBeforeCursor(1500, 0)` et `getTextAfterCursor(300, 0)` : c'est le texte du champ lui-même, dans toutes les apps. |
| Jamais dans les champs mot de passe ni les gestionnaires de mots de passe | Ne pas lire si `inputType` est une variante mot de passe (`TYPE_TEXT_VARIATION_PASSWORD`, `VISIBLE_PASSWORD`, `WEB_PASSWORD`, `TYPE_NUMBER_VARIATION_PASSWORD`), si `IME_FLAG_NO_PERSONALIZED_LEARNING` est posé (mode incognito), et pour les paquets de gestionnaires de mots de passe (même liste que `NO_FIELD_TEXT`). |
| Champ illisible → dernières dictées dans la même fenêtre | Presque jamais utile ; à garder pour les rares apps qui renvoient `null` (certains terminaux, jeux). |
| `Surrounding::prepare_transcript`, `strip_repeats`, `spacing` | Identiques (Rust). |

### 2.3 Réécrire toute la phrase (niveau 2)

Windows sélectionne la partie modifiée par UI Automation (`caret::select_span`), relit la sélection, puis colle par-dessus. Sur Android :

1. `beginBatchEdit()`.
2. Relire `getTextBeforeCursor`/`getTextAfterCursor` et vérifier que la phrase n'a pas changé pendant la requête (même contrôle que `select_span`).
3. Position absolue du curseur : `getExtractedText(...).selectionStart` (ou `onUpdateSelection`, que le clavier reçoit en continu).
4. `setSelection(curseur + start, curseur + end)`, vérifier `getSelectedText() == old`, puis `commitText(new, 1)`. Ou `deleteSurroundingText` + `commitText` quand la plage touche le curseur.
5. `endBatchEdit()`. En cas d'écart : nouvelle réécriture pour une simple insertion, comme aujourd'hui.

Fiable partout sauf quelques éditeurs riches (Google Docs, certains WebView) qui gèrent mal `setSelection` ; le contrôle de l'étape 4 suffit à ne rien abîmer.

### 2.4 Corriger un texte (raccourci Ctrl+Maj+C)

| Windows | Android |
|---|---|
| Raccourci de correction | Bouton « Corriger » dans la barre du clavier. |
| `caret::correction_target` : sélection (4 000 caractères au plus) ou phrase au curseur | `getSelectedText(0)`, sinon `Sentence::find`/`previous` sur le texte autour du curseur. |
| Bulle de proposition non activante (`Proposal.tsx`), Appliquer / Ignorer, timeout 90 s | Panneau dans la zone du clavier, à la place des touches : changements barrés/soulignés, Appliquer, Ignorer. Taper ou déplacer le curseur (`onUpdateSelection`) l'annule. |
| `insert::apply_changes` : chaque changement, du dernier au premier | Même ordre, avec `setSelection` + `commitText` dans un `batchEdit`. |
| Mistral Small, Gemini en secours, `proofread_ok`, `sentence::changes` | Identique (Rust). |

### 2.5 Réglages, historique, statistiques, coûts

- **Clés API** : DPAPI → **Android Keystore** (clé AES-GCM non exportable qui chiffre `keys.bin`), côté Kotlin ; les clés sont passées à Rust à l'ouverture. Vérification de la clé et détection de la région Azure (`find_region`) : identiques.
- **Réglages** : le même `settings.json`, avec les champs propres à Windows ignorés (raccourci, bouton flottant, démarrage auto) et quelques nouveaux (vibration, hauteur du clavier).
- **Historique, statistiques, calendrier d'activité, coûts** : même base SQLite, même code (`history.rs` déplacé). Seuls les écrans sont à refaire en Compose. La page d'accueil Windows (`History.tsx`, `Insights.tsx`, `Cost.tsx`) sert de maquette.
- **Copier / recoller depuis l'historique** : un panneau « dernières dictées » dans le clavier permet de réinsérer un texte en un tap.
- **Langue de l'interface** : les 10 langues de `app/src/locales/*.ts`. Un petit script peut générer les `strings.xml` à partir des mêmes clés pour ne traduire qu'une fois.
- **Mises à jour** : pas de `tauri-plugin-updater`. APK sur GitHub Releases au début (installation manuelle), Play Store ensuite.

### 2.6 Synchro entre appareils

Windows écrit un fichier chiffré par PC dans un dossier OneDrive/Drive/Dropbox (`sync.rs`). Le format (XChaCha20-Poly1305, clé Argon2, fusion par `updated_at`) se reprend tel quel si la partie chiffrement + fusion passe dans `stm-engine` et que seuls les accès fichiers restent propres à chaque plateforme.

Le problème est l'accès au dossier : Android n'a pas de dossier OneDrive synchronisé sur le disque. Options :

1. **Storage Access Framework** : l'utilisateur choisit le dossier `SpeakingToMe-Sync` dans le sélecteur système (OneDrive et Dropbox exposent leurs fichiers ainsi ; Google Drive moins bien pour les dossiers). Lecture/écriture par `DocumentFile`, sans surveillance en temps réel : synchro à l'ouverture des réglages et après chaque dictée, au plus toutes les quelques minutes.
2. **API de Google Drive ou OneDrive** directement : plus fiable, mais connexion OAuth et code par service.

À faire en dernier ; commencer par l'option 1 et voir avec quels services elle tient.

---

## 3. Mise en route (premier lancement)

Un clavier a plus d'étapes qu'une app Windows ; l'activité de réglages guide l'utilisateur :

1. Clé API (comme `Activation.tsx`).
2. Autoriser le micro : un IME ne peut pas demander une permission lui-même, c'est l'activité qui demande `RECORD_AUDIO`.
3. Activer le clavier dans les réglages Android (`Settings.ACTION_INPUT_METHOD_SETTINGS`), puis le choisir (`InputMethodManager.showInputMethodPicker()`).
4. Un champ d'essai, comme sur Windows.

Android affiche un avertissement au moment d'activer un clavier tiers (« ce clavier peut collecter tout ce que vous tapez »). La politique du Play Store exige en plus une déclaration claire de ce qui est envoyé à un service en ligne (l'audio, et le texte du champ quand l'option est active). La section « Confidentialité » du README en est la base.

---

## 4. La partie clavier

### 4.1 Option A : clavier orienté voix (recommandé pour commencer)

Une seule rangée de touches sous une grande zone micro :

```
┌────────────────────────────────────────────┐
│  FR ▾          ( 🎤  maintenir / taper )   ✕ │   ← onde du niveau pendant l'écoute
├────────────────────────────────────────────┤
│ ⌨  │  ,  │  .  │   espace   │  ?  │ ⌫ │ ↵ │
│     Corriger      Dernières dictées        │
└────────────────────────────────────────────┘
```

- **⌨ revient au clavier habituel** (`switchToPreviousInputMethod()`), et un appui long ouvre le choix des claviers. C'est le modèle des claviers vocaux existants : on tape avec Gboard ou SwiftKey, on passe à Speaking To Me pour dicter, on revient.
- **⌫** avec répétition à l'appui long ; un glissement vers la gauche efface le dernier mot (ou la dernière dictée).
- **↵** suit `imeOptions` : Envoyer, Rechercher, Suivant, ou retour à la ligne.
- **Espace** : glisser sur l'espace déplace le curseur, comme dans Gboard.
- Option « revenir automatiquement au clavier précédent après la dictée ».

Volume de travail : quelques semaines. Pas de dispositions de touches, pas de dictionnaire de prédiction.

> À vérifier : un IME qui déclare un sous-type `imeSubtypeMode="voice"` peut être lancé par la touche micro de certains claviers (le clavier AOSP le fait via `shortcutInputMethodsAndSubtypes`). Gboard ouvre toujours sa propre saisie vocale, a priori ; SwiftKey et d'autres sont à tester. Si ça marche, l'utilisateur garde son clavier et notre dictée s'ouvre depuis sa touche micro.

### 4.2 Option B : clavier complet

Tout ce que fait Gboard à la main : dispositions AZERTY / QWERTY / QWERTZ selon la langue, majuscules et verrouillage, chiffres et symboles, accents à l'appui long, majuscule automatique en début de phrase, répétition des touches, vibration, thème clair/sombre, hauteur réglable, et surtout **suggestions et correction automatique pendant la frappe**, qui demandent un dictionnaire par langue et un modèle de prédiction. Sans ces suggestions, un clavier complet paraît vite moins bon que celui qu'il remplace.

Une voie intermédiaire : bâtir sur un clavier libre existant (FlorisBoard, HeliBoard : licences Apache-2.0 / GPL-3.0, à vérifier selon la licence voulue) et y ajouter notre zone micro, plutôt que repartir de zéro. Le correcteur de Speaking To Me (bouton Corriger) peut remplacer une partie de la correction automatique.

Volume de travail : plusieurs mois si on part de zéro.

---

## 5. Ordre de construction proposé

| Phase | Contenu | Résultat |
|---|---|---|
| **0. Refactor** | Créer `stm-engine` : pipelines, réglages de dictée, session de dictée (→ `Insert` / `Replace`), correction, SQLite. L'app Windows l'utilise ; les tests existants passent. | Une seule logique pour les deux plateformes. |
| **1. Socle Android** | `stm-ffi` (UniFFI), compilation `cargo-ndk`, projet Gradle, une activité de test qui enregistre et affiche le texte. | Une dictée qui marche sur le téléphone, sans clavier. |
| **2. Clavier vocal** | IME option A : micro maintenu/tapé, annuler, `commitText`, touches de base, focus audio, vibration. Réglages : clé, langue, style. Mise en route. | Utilisable au quotidien. |
| **3. Contexte** | Catégorie par paquet, lecture du champ (sauf mots de passe), niveau 2 avec `setSelection`. | Parité avec la dictée contextuelle de Windows. |
| **4. Correction** | Bouton Corriger, panneau de changements, application. | Parité avec Ctrl+Maj+C. |
| **5. Données** | Dictionnaire, historique, statistiques, coûts, dernières dictées dans le clavier, 10 langues. | Parité avec les pages de l'app Windows. |
| **6. Synchro** | Dossier choisi par SAF, même format de fichier. | Dictionnaire et historique partagés avec les PC. |
| **7. Clavier complet** | Option B, si on la décide. | — |

## 6. Risques

- **Réseau mobile** : la latence varie beaucoup en 4G ; `warm()` et les délais de `audio_timeout` aident. Afficher clairement « pas de réseau » plutôt que d'attendre.
- **Éditeurs riches** (Google Docs, Notion, certains WebView) : `setSelection` et `getTextAfterCursor` y sont parfois approximatifs. Le contrôle avant remplacement protège le texte ; garder un champ de test comme `bench/field-test.html` (dans Chrome Android) pour vérifier.
- **Taille de l'APK** : `voice-core` + `reqwest` + SQLite + tokio, compté en quelques Mo par architecture. Acceptable.
- **Play Store** : déclaration de confidentialité pour un clavier qui envoie de l'audio et du texte à un service en ligne ; prévoir la page de confidentialité.
- **Micro Bluetooth** : le passage en SCO est capricieux selon les casques ; commencer par le micro du téléphone.
