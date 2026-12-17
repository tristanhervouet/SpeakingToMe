# Privacy policy — Speaking To Me

*Last updated: December 17, 2026*

Speaking To Me is a voice dictation app for Windows and Android. It has no server of its own, no account, no analytics and no advertising. The developer receives none of your data.

## What the app handles, and where it goes

- **Your voice.** While you dictate, the audio is sent to the speech and writing services you set up yourself (such as Azure Speech, Google Gemini, Mistral or OpenAI), with your own API keys, to be turned into text. Those services handle it under their own privacy policies. The audio is not kept by the app.
- **The text around the cursor.** Only if you turn on that option, a short excerpt of the field you are writing in is sent with the audio, so the dictation fits the text. It is never read in password fields or password managers.
- **Your API keys** stay on your device, encrypted by the system (Android Keystore, Windows DPAPI).
- **History, dictionary and statistics** are stored on your device only. You can turn the history off and clear it at any time.

## Google Drive sync (optional)

If you turn on sync, the app uses your Google account to read and write its own sync folder (`SpeakingToMe-Sync`) in **your** Google Drive. It does not open, read, change or share any other file.

What it stores there (your dictionary, history, usage statistics and settings) is encrypted on your device with a passphrase only you know (XChaCha20-Poly1305, key derived with Argon2) before it is uploaded. Neither Google nor the developer can read it.

The use of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements. Data from Google Drive is used only to provide sync to you, is never transferred to anyone else, and is never used for advertising or to train AI models.

You can stop sync at any time in the app, and revoke its access at <https://myaccount.google.com/permissions>. Deleting the `SpeakingToMe-Sync` folder in your Drive removes everything it stored.

## Contact

Questions: open an issue at <https://github.com/tristanhervouet/SpeakingToMe/issues>.

---

# Politique de confidentialité — Speaking To Me

Speaking To Me est une application de dictée vocale pour Windows et Android. Elle n'a ni serveur, ni compte, ni statistiques d'usage envoyées, ni publicité. Le développeur ne reçoit aucune de vos données.

- **Votre voix** est envoyée, pendant la dictée, aux services de reconnaissance et d'écriture que vous configurez vous-même (Azure Speech, Google Gemini, Mistral, OpenAI…), avec vos propres clés API. L'app ne la conserve pas.
- **Le texte autour du curseur** n'est envoyé que si vous activez cette option, et jamais dans un champ de mot de passe.
- **Vos clés API** restent sur votre appareil, chiffrées par le système.
- **L'historique, le dictionnaire et les statistiques** restent sur votre appareil.
- **La synchronisation Google Drive** (facultative) n'accède qu'au dossier `SpeakingToMe-Sync` de votre Drive. Son contenu est chiffré sur l'appareil avec une phrase secrète que vous seul connaissez : ni Google ni le développeur ne peuvent le lire. L'usage des données reçues des API Google respecte la politique Google API Services User Data Policy, exigences « Limited Use » comprises.
