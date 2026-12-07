# Speaking To Me sur macOS : fonctionnalités et plan de portage

État au 6 décembre 2026, version 1.3.1. Ce document sert de point de départ pour le portage. L'architecture générale, le build et les releases Windows sont décrits dans [HANDOFF.md](../HANDOFF.md).

## En bref

- **Bonne nouvelle** : la stack (Tauri 2 + React + Rust) tourne déjà sur macOS. L'interface entière, le cœur `voice-core` (fournisseurs, prompts, dictionnaire), SQLite, l'historique, les statistiques, la synchro chiffrée et la capture micro (`cpal`, qui utilise CoreAudio) se portent sans réécriture.
- **Le travail réel** se trouve dans environ 10 fichiers Rust de `app/src-tauri/src/` qui appellent directement l'API Win32 (environ 60 appels), sans aucune garde `#[cfg(windows)]` aujourd'hui. Ces fichiers couvrent le raccourci global, le collage, les fenêtres flottantes qui ne prennent pas le focus, la détection de l'app active, la position du curseur texte et le stockage des clés.
- **Le gros sujet propre à macOS** : les **permissions** (Accessibilité, Micro, éventuellement Surveillance de l'entrée), la **signature** et la **notarisation** Apple. La distribution hors Mac App Store est obligatoire, parce que le sandbox de l'App Store interdit d'écouter le clavier et d'envoyer des touches à d'autres apps.

---

## 1. Liste complète des fonctionnalités

Pour chaque fonctionnalité : le fichier qui la porte et ce que le portage demande.
✅ = portable tel quel · 🟡 = petites adaptations · 🔴 = réécriture avec les API macOS

### Dictée

| Fonctionnalité | Détail | Fichier(s) | Portage |
|---|---|---|---|
| Push-to-talk | Maintenir la touche (Ctrl gauche par défaut), parler, relâcher. Délai de maintien réglable (0,3 s par défaut). | `hotkey.rs`, `dictation.rs` | 🔴 hooks bas niveau → `CGEventTap` |
| Raccourci personnalisé | Combinaison (Ctrl+Espace), touche seule (F8), bouton latéral de souris. La touche principale est avalée, un modificateur seul ne l'est jamais. Ctrl+C et Ctrl+clic continuent de marcher (annulation si une autre touche est pressée). AltGr ignoré. | `hotkey.rs` | 🔴 même logique, nouvelle source d'événements, noms de touches (⌃ ⌥ ⌘ fn) |
| Mains libres | Double-tap pour démarrer, tap pour finir ; Échap annule (avalé seulement pendant une dictée) ; arrêt automatique après 1 min | `hotkey.rs`, `dictation.rs` | ✅ logique / 🔴 source d'événements |
| Pipeline voix | Voxtral Mini Transcribe 3 puis Mistral Medium, avec Gemini Flash en secours ; silences retirés ; connexion ouverte pendant qu'on parle ; timeouts | `crates/voice-core`, `dictation.rs` | ✅ |
| Capture micro | Thread dédié, downmix et rééchantillonnage, vumètre, choix du périphérique, « périphérique par défaut » | `audio.rs` | ✅ (`cpal` → CoreAudio) + permission Micro |
| Multilingue | Détection automatique (y compris un mélange FR/EN) ou langue forcée ; langues favorites | `voice-core`, `settings.rs` | ✅ |
| Texte propre | Mots de remplissage, répétitions et auto-corrections retirés ; 3 styles × 3 niveaux de correction | `voice-core/prompt.rs` | ✅ |
| Collage dans l'app active | Presse-papiers (marqué pour que les gestionnaires de presse-papiers l'ignorent) + Ctrl+V, puis restauration de l'ancien contenu (tous formats) | `insert.rs` | 🔴 `NSPasteboard` + ⌘V via `CGEvent` |
| Cible protégée | App lancée en administrateur : le collage est bloqué, le texte reste dans le presse-papiers et la pastille le signale | `insert.rs` | 🟡 équivalent mac : *Secure Input* (champs mot de passe, certains terminaux) |
| Rendre le focus | Si un clic sur le bouton flottant a pris le focus, on le rend à l'app précédente avant de coller | `insert.rs` | 🟡 inutile avec un `NSPanel` non activant, sinon `NSRunningApplication.activate` |

### Fenêtres flottantes

| Fonctionnalité | Détail | Fichier(s) | Portage |
|---|---|---|---|
| Pastille d'enregistrement | Toujours au premier plan, ne prend jamais le focus, ignore la souris ; placée près du champ de saisie sinon en bas de l'écran ; filet de sécurité si la webview « s'endort » | `pill.rs`, `Pill.tsx` | 🔴 `NSPanel` non activant, niveau flottant, visible sur tous les Spaces et par-dessus le plein écran |
| Position près du champ | Champ focalisé et curseur texte via UI Automation, puis caret Win32 en secours | `caret.rs` | 🔴 API d'accessibilité (`AXUIElement`) |
| Bouton micro flottant | Déplaçable, position mémorisée, 3 tailles, opacité réglable, étiquette de langue cliquable, masquable depuis la barre des menus | `bubble.rs`, `Bubble.tsx` | 🔴 `NSPanel` + déplacement à la souris |
| Menu micro au survol | Survoler la pastille ou le bouton ouvre un mini-menu (micro, langue) ; sortir le ferme | `menu.rs`, `Menu.tsx` | 🔴 position souris (`NSEvent.mouseLocation`) ou tracking areas |

### Adaptation au contexte

| Fonctionnalité | Détail | Fichier(s) | Portage |
|---|---|---|---|
| Détection de l'app active | Exécutable au premier plan (`outlook`, `slack`…) → catégorie (email, messagerie, IA/code, document, autre) | `context.rs` | 🔴 `NSWorkspace.frontmostApplication` → **bundle id** (`com.tinyspeck.slackmacgap`…) ; table de correspondance à refaire |
| Site dans un navigateur | Titre de la fenêtre lu au moment de la dictée (jamais stocké) pour reconnaître Gmail, ChatGPT… | `context.rs` | 🔴 titre via Accessibilité (`kAXFocusedWindow` → `kAXTitle`), sans demander l'Enregistrement d'écran |
| Styles par app | Style et niveau par catégorie, catégorie modifiable app par app | `Styles.tsx`, `db.rs` | ✅ (les identifiants d'apps changent) |

### Données et compte

| Fonctionnalité | Détail | Fichier(s) | Portage |
|---|---|---|---|
| Premier lancement | Clés API vérifiées auprès du fournisseur, micro + vumètre, zone d'essai | `Activation.tsx` | 🟡 ajouter une étape **Permissions** (Micro, Accessibilité) |
| Clés API chiffrées | DPAPI Windows, jamais dans `settings.json` ni envoyées à l'interface | `secrets.rs` | 🔴 **Trousseau macOS** (crate `keyring` ou `security-framework`) |
| Dictionnaire | Termes (envoyés à Voxtral en `context_bias`) et remplacements `a -> b` | `Dictionary.tsx`, `db.rs` | ✅ |
| Historique | Groupé par jour, recherche, copier, recoller, éditer (propose les nouveaux mots au dictionnaire), supprimer ; durée de conservation | `History.tsx`, `history.rs` | ✅ |
| Statistiques | Mots, mots/min, temps gagné, mots corrigés, calendrier d'activité, séries, mots par catégorie | `Insights.tsx`, `history.rs` | ✅ |
| Coûts | Estimation des coûts Mistral et Gemini (mois, total, par dictée), prix modifiables | `Cost.tsx` | ✅ |
| Synchro entre machines | Dossier cloud (OneDrive, Google Drive, Dropbox), un fichier chiffré par appareil (XChaCha20-Poly1305 + Argon2), fusion, surveillance du dossier | `sync.rs`, `Sync.tsx` | ✅ chiffrement et fusion / 🟡 suggestions de dossiers (`~/Library/CloudStorage/…`, iCloud Drive) et clé de synchro → Trousseau. **Bonus : synchro Windows ↔ Mac automatique** |
| Réglages | JSON dans le dossier de données de l'app | `settings.rs` | ✅ (`app_data_dir()` → `~/Library/Application Support/com.speakingtome.app`) |
| Journal | `app.log`, événements et temps seulement | `log.rs` | ✅ |

### Intégration système

| Fonctionnalité | Détail | Fichier(s) | Portage |
|---|---|---|---|
| Icône de zone de notification | Ouvrir, langue (favoris), bouton flottant, quitter ; point orange quand une mise à jour est disponible | `tray.rs` | 🟡 icône de barre des menus en *template* (monochrome) |
| Démarrage avec le système | Plugin autostart | `lib.rs` | ✅ déjà configuré en `LaunchAgent` |
| Instance unique | Relancer l'app ouvre la fenêtre existante | `lib.rs` | ✅ |
| Mises à jour intégrées | GitHub Releases + `latest.json` signé | `updater.ts`, `Updates.tsx` | 🟡 artefacts `.app.tar.gz` et entrées `darwin-aarch64` / `darwin-x86_64` dans `latest.json` |
| Langue de l'interface | FR/EN, suit la langue du système | `i18n.rs`, `i18n.ts` | 🟡 crate `sys-locale` ; textes « Windows », « Ctrl » à adapter (environ 30 occurrences) |
| Installeur | NSIS, par utilisateur, images de marque | `tauri.conf.json`, `installer/` | 🔴 → `.dmg` signé et notarisé |

---

## 2. Correspondance des API Windows → macOS

| Besoin | Windows (actuel) | macOS (à faire) | Crates conseillées |
|---|---|---|---|
| Écouter et avaler des touches et clics globaux | `SetWindowsHookEx(WH_KEYBOARD_LL / WH_MOUSE_LL)` | `CGEventTapCreate` (tap actif, pas *listen-only*, pour pouvoir avaler) sur `keyDown/keyUp/flagsChanged/otherMouseDown`. Réactiver le tap s'il reçoit `kCGEventTapDisabledByTimeout`. | `objc2-core-graphics`, ou `core-graphics` |
| Modificateur seul (Ctrl, ⌥, fn) | `VK_LCONTROL`… | Événements `flagsChanged` + keycode (59 = ⌃ gauche, 61 = ⌥ droite, 63 = fn) | idem |
| Nom d'une touche | `GetKeyNameTextW` | `UCKeyTranslate` + `TISCopyCurrentKeyboardLayoutInputSource`, ou une table fixe | `objc2-carbon` / table |
| Envoyer Ctrl+V | `SendInput` | `CGEventCreateKeyboardEvent(kVK_ANSI_V)` + drapeau ⌘, `CGEventPost(kCGHIDEventTap)` | `objc2-core-graphics` |
| Presse-papiers complet + restauration | `clipboard-win` (tous les formats) | `NSPasteboard.generalPasteboard` : sauvegarder chaque `NSPasteboardItem` et chacun de ses types, puis les remettre | `objc2-app-kit` |
| Marquer « ne pas enregistrer » | Format personnalisé exclu par WinPaste | Type `org.nspasteboard.TransientType` (+ `ConcealedType`), convention reconnue par Maccy, Paste, Raycast… | idem |
| Cible bloquée | Jeton d'élévation du processus | `IsSecureEventInputEnabled()` | Carbon |
| Fenêtre qui ne prend pas le focus | `WS_EX_NOACTIVATE`, `ShowWindow(SW_SHOWNOACTIVATE)` | Convertir en `NSPanel` avec `NSWindowStyleMaskNonactivatingPanel`, `orderFrontRegardless`, niveau `NSStatusWindowLevel`, `collectionBehavior = canJoinAllSpaces \| fullScreenAuxiliary` | plugin **`tauri-nspanel`** (fait exactement ça) ou `objc2-app-kit` via `window.ns_window()` |
| Ignorer la souris | `WS_EX_TRANSPARENT` | `window.set_ignore_cursor_events(true)` (Tauri, multiplateforme) | Tauri |
| Pas d'icône dans le Dock | n/a | `app.set_activation_policy(ActivationPolicy::Accessory)` (repasser en `Regular` quand la fenêtre principale est ouverte, si on veut) | Tauri |
| Position et boutons de la souris | `GetCursorPos`, `GetAsyncKeyState` | `NSEvent.mouseLocation`, `NSEvent.pressedMouseButtons` | `objc2-app-kit` |
| DPI | `GetDpiForWindow` | `backingScaleFactor` / `scale_factor()` de Tauri. **Attention** : origine des coordonnées en bas à gauche avec Cocoa, en haut à gauche avec CoreGraphics et l'Accessibilité | — |
| App au premier plan | `GetForegroundWindow` + `QueryFullProcessImageNameW` | `NSWorkspace.sharedWorkspace.frontmostApplication` → `bundleIdentifier`, `localizedName` | `objc2-app-kit` |
| Titre de fenêtre (site web) | `GetWindowTextW` | `AXUIElementCreateApplication(pid)` → `kAXFocusedWindowAttribute` → `kAXTitleAttribute` | `objc2-application-services` ou `accessibility-sys` |
| Champ focalisé et curseur texte | UI Automation (`IUIAutomation`) + `GetGUIThreadInfo` | `AXUIElementCreateSystemWide` → `kAXFocusedUIElementAttribute` → `kAXSelectedTextRangeAttribute` + `kAXBoundsForRangeParameterizedAttribute` ; à défaut `kAXPosition`/`kAXSize` du champ. Pour Chrome et Electron, positionner `AXManualAccessibility = true` sur l'app. | idem |
| Clés API chiffrées | DPAPI (`CryptProtectData`) | Trousseau (Keychain) | `keyring` (feature `apple-native`) |
| Langue du système | `GetUserDefaultUILanguage` | `NSLocale.preferredLanguages` | `sys-locale` (multiplateforme, marche aussi sur Windows) |
| Dossiers cloud | `%OneDrive%`, `%USERPROFILE%\Dropbox`… | `~/Library/CloudStorage/OneDrive-*`, `~/Library/CloudStorage/GoogleDrive-*/My Drive`, `~/Library/CloudStorage/Dropbox*` ou `~/Dropbox`, `~/Library/Mobile Documents/com~apple~CloudDocs` (iCloud) | `dirs` |

Une famille de crates à privilégier : **`objc2`** (`objc2-app-kit`, `objc2-foundation`, `objc2-core-graphics`, `objc2-application-services`). Elle est maintenue, typée, et c'est celle que Tauri utilise désormais en interne.

---

## 3. Permissions macOS (le point qui surprend le plus)

| Permission | Pourquoi | Comment la demander |
|---|---|---|
| **Micro** | Enregistrer | `NSMicrophoneUsageDescription` dans `Info.plist` (voir `bundle.macOS.infoPlist` dans Tauri) ; la demande apparaît au premier accès. Entitlement `com.apple.security.device.audio-input` avec le *hardened runtime*. |
| **Accessibilité** | Tap clavier actif (avaler des touches), envoyer ⌘V, lire le champ focalisé et le titre de fenêtre | `AXIsProcessTrustedWithOptions({kAXTrustedCheckOptionPrompt: true})` ouvre le dialogue ; l'utilisateur doit cocher l'app dans Réglages Système → Confidentialité et sécurité → Accessibilité. **Pas de notification quand c'est accordé** : vérifier toutes les secondes depuis l'écran d'accueil. |
| Surveillance de l'entrée | Nécessaire seulement pour un tap *listen-only* | `CGPreflightListenEventAccess` / `CGRequestListenEventAccess`. L'Accessibilité suffit en général pour un tap actif ; à vérifier sur la version de macOS ciblée. |
| ~~Enregistrement d'écran~~ | À éviter : c'est ce qu'on obtiendrait en lisant les titres via `CGWindowList` | Passer par l'Accessibilité à la place |

**Piège de développement** : la permission Accessibilité est liée à la signature du binaire. Chaque recompilation non signée peut la faire « perdre » (l'app reste cochée mais ne marche plus). Solutions :
- signer les builds de dev avec un certificat stable (même un certificat auto-signé créé dans Trousseau d'accès) ;
- en `tauri dev`, c'est parfois le **Terminal** (ou l'IDE) qui reçoit la permission, puisqu'il est le processus parent ;
- remise à zéro : `tccutil reset Accessibility com.speakingtome.app`.

**Raccourci par défaut** : Ctrl gauche marche sur Mac, mais il est moins naturel. Les apps de dictée Mac utilisent souvent **fn (🌐)** ou **⌥ droite**. Si on choisit fn, prévenir que macOS l'utilise déjà pour sa propre dictée et ses emojis (Réglages → Clavier → « Appuyer sur 🌐 pour »). Recommandation : **⌥ droite par défaut**, fn proposé en option.

---

## 4. Techniques pour lancer le développement

### Étape 0 : préparer le terrain sur Windows (avant d'avoir un Mac sous la main)

1. **Isoler le code Windows derrière une couche plateforme**, dans un seul dépôt (pas de fork) :
   ```
   app/src-tauri/src/platform/
     mod.rs        // API commune : fonctions et types neutres
     windows/      // le code Win32 actuel, déplacé
     macos/        // nouvelles implémentations
   ```
   ```rust
   // platform/mod.rs
   #[cfg(target_os = "windows")] mod windows;
   #[cfg(target_os = "windows")] pub use windows::*;
   #[cfg(target_os = "macos")]   mod macos;
   #[cfg(target_os = "macos")]   pub use macos::*;
   ```
   Interfaces à extraire (une par fichier actuel) : `hotkey::start(listener)`, `insert::paste(text)`, `caret::focused_field() -> Option<Rect>`, `context::active_app() -> Option<(app_id, title)>`, `secrets::protect/unprotect(bytes)`, `panel::make_nonactivating(window)`, `panel::show/hide(window)`, `mouse::position()`, `system_language()`.
2. **Séparer la logique pure des appels système**. Une grande partie de `hotkey.rs` (machine à états du maintien, double-tap, annulation) et de `context.rs` (classification) ne dépend pas de Windows. La garder hors de `platform/` permet de la réutiliser telle quelle, avec ses tests.
3. **Déplacer les dépendances Windows** dans `Cargo.toml` :
   ```toml
   [target.'cfg(windows)'.dependencies]
   windows = { version = "0.62.2", features = [ ... ] }
   webview2-com = "0.39"
   clipboard-win = "5.4.3"

   [target.'cfg(target_os = "macos")'.dependencies]
   objc2 = "*"
   objc2-foundation = "*"
   objc2-app-kit = "*"
   objc2-core-graphics = "*"
   objc2-application-services = "*"
   keyring = { version = "3", features = ["apple-native"] }
   tauri-nspanel = { git = "https://github.com/ahkohd/tauri-nspanel", branch = "v2" }
   ```
   (versions à fixer au moment du portage)
4. **Vérifier que Windows marche toujours à l'identique** (`cargo test --workspace` + un tour manuel), puis commiter. Ce refactoring est sans risque fonctionnel et peut se faire tout de suite.
5. **Stubs macOS** : chaque fonction de `platform/macos` commence en `unimplemented!()` ou no-op. On peut déjà vérifier que ça compile depuis Windows avec `cargo check --target aarch64-apple-darwin` (seulement pour la partie Rust ; l'édition de liens demande un Mac).

### Étape 1 : un Mac et une CI

- Mac Apple Silicon conseillé, avec Xcode Command Line Tools (`xcode-select --install`), Rust (`rustup`), Node.js.
- `npm install && npm run tauri dev` dans `app/`. Avec les stubs, l'interface entière doit s'ouvrir : réglages, historique, dictionnaire, statistiques. **Premier jalon visible.**
- Ajouter un job `macos-latest` à `.github/workflows/release.yml` (matrice avec `tauri-apps/tauri-action`), d'abord en simple `cargo check` / build non signé.

### Étape 2 : jalons, dans l'ordre conseillé

| # | Jalon | Contenu | Difficulté |
|---|---|---|---|
| 1 | **Ça compile et ça s'ouvre** | Stubs, UI, SQLite, réglages, icône de barre des menus, `ActivationPolicy::Accessory` | Faible |
| 2 | **Permissions + micro** | Étape Permissions dans `Activation.tsx`, `Info.plist`, vumètre qui bouge | Faible |
| 3 | **Raccourci global** | `CGEventTap` sur un thread avec sa propre `CFRunLoop`, brancher la machine à états existante, Échap | Moyenne à élevée |
| 4 | **Collage** | Sauvegarde/restauration `NSPasteboard`, ⌘V, Secure Input. **Fin du jalon : on peut dicter de bout en bout (MVP)** | Moyenne |
| 5 | **Pastille non activante** | `tauri-nspanel`, niveau, Spaces, plein écran, filet de sécurité de la webview | Moyenne |
| 6 | **Clés dans le Trousseau** | `secrets.rs` + `sync.key` | Faible |
| 7 | **Contexte** | Bundle id + titre via Accessibilité, table des apps Mac (Mail, Outlook, Slack, Messages, Xcode, Notes, Pages…) | Faible à moyenne |
| 8 | **Pastille près du champ** | `AXUIElement`, conversion de coordonnées, Chrome/Electron | Élevée (ce jalon peut attendre) |
| 9 | **Bouton flottant + menu au survol** | Panel déplaçable, survol | Moyenne |
| 10 | **Synchro** | Suggestions de dossiers macOS, test Windows ↔ Mac | Faible |
| 11 | **Distribution** | Compte Apple Developer (99 $/an), certificat *Developer ID Application*, hardened runtime, notarisation, `.dmg`, updater `darwin-*`, CI signée | Moyenne (surtout de la configuration) |
| 12 | **Textes** | « Windows » → « macOS », ⌃ ⌥ ⌘ dans l'enregistreur de raccourci, libellés micro | Faible |

### Conseils pratiques

- **Lire du code de référence open source** : Tauri lui-même (`tao` pour la boucle d'événements macOS), `tauri-nspanel` (panneaux non activants), `rdev` ou `rdev-fork` (event taps en Rust), `enigo` (envoi de touches), et les apps de dictée open source pour Mac qui résolvent exactement les mêmes problèmes de collage et de raccourci.
- **Thread principal** : la plupart des appels AppKit (`NSPanel`, `NSPasteboard` dans certains cas, `NSWorkspace`) doivent se faire sur le thread principal. Avec Tauri : `app.run_on_main_thread(...)`. Le tap clavier, lui, vit sur son propre thread avec sa `CFRunLoop`.
- **Délais du collage** : sur Mac, laisser environ 50 à 150 ms entre ⌘V et la restauration du presse-papiers, sinon certaines apps (Electron, Office) collent l'ancien contenu. Rendre ce délai réglable dans un premier temps.
- **Tester la matrice d'apps** tôt : Safari, Chrome, Mail, Notes, Slack, VS Code, Terminal (Secure Input), Word, champs de mot de passe, apps en plein écran, plusieurs écrans dont un Retina.
- **Universal binary** ou deux builds : `npm run tauri build -- --target universal-apple-darwin` couvre Intel et Apple Silicon en un seul `.app`.
- **Signature dans la CI** : Tauri lit `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (mot de passe d'app), `APPLE_TEAM_ID` comme secrets GitHub. La clé de signature de l'updater (`TAURI_SIGNING_PRIVATE_KEY`) reste la même que pour Windows.
- **Avec Claude Code sur le Mac** : ouvrir le dépôt, lui donner ce fichier et `HANDOFF.md`, et avancer jalon par jalon (un jalon = une branche = une PR), en gardant le build Windows vert dans la CI.

## 5. Questions à trancher avant de commencer

1. Raccourci par défaut sur Mac : ⌥ droite, fn ou ⌃ gauche ?
2. Icône dans le Dock ou seulement dans la barre des menus ?
3. Versions de macOS minimum (13 Ventura ? 14 Sonoma ?) et Intel ou Apple Silicon seulement ?
4. Qui porte le compte Apple Developer (personne physique ou société) ? Le nom affiché dans les dialogues de sécurité en dépend.
