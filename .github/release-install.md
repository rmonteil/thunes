## Install Thunes

| Computer | File to download |
| --- | --- |
| Ubuntu / Debian | `Thunes_…_amd64.deb`, then `sudo apt install ./Thunes_…_amd64.deb` |
| Mac (Intel or Apple silicon) | `Thunes_…_universal.dmg`, then drag Thunes into Applications |
| Windows 10 or 11 | `Thunes_…_x64-setup.exe` |
| Android phone (Android 7 or later) | `Thunes_…_android.apk`: open it on the phone, then allow your browser or file manager to install apps when Android asks |

Thunes is not signed by Apple or Microsoft yet, so a warning shows on first launch (only once):

- **Mac**: open Thunes, close the message saying it cannot be verified, then go to **System Settings › Privacy & Security**, scroll down and click **Open Anyway**. On older macOS versions, **right-click Thunes › Open** is enough. If macOS says the app is "damaged", run in Terminal: `xattr -cr /Applications/Thunes.app`.
- **Windows**: on the blue "Windows protected your PC" screen, click **More info** then **Run anyway**.

- **Android**: Thunes is not on the Play Store. When Android asks, allow installing apps from the browser (or file manager) you used, then confirm. Google Play Protect may show a warning for an app it does not know: choose **Install anyway**.

To use the same vault on your computer and your phone, see **Réglages › Sécurité › Synchroniser entre appareils** in the app.

After that, Thunes updates itself (Réglages › Préférences › Mises à jour in the app, whose interface is in French).
