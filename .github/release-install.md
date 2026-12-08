## Install Thunes

| Computer | File to download |
| --- | --- |
| Ubuntu / Debian | `Thunes_…_amd64.deb`, then `sudo apt install ./Thunes_…_amd64.deb` |
| Mac (Intel or Apple silicon) | `Thunes_…_universal.dmg`, then drag Thunes into Applications |
| Windows 10 or 11 | `Thunes_…_x64-setup.exe` |

Thunes is not signed by Apple or Microsoft yet, so a warning shows on first launch (only once):

- **Mac**: open Thunes, close the message saying it cannot be verified, then go to **System Settings › Privacy & Security**, scroll down and click **Open Anyway**. On older macOS versions, **right-click Thunes › Open** is enough. If macOS says the app is "damaged", run in Terminal: `xattr -cr /Applications/Thunes.app`.
- **Windows**: on the blue "Windows protected your PC" screen, click **More info** then **Run anyway**.

After that, Thunes updates itself (Réglages › Préférences › Mises à jour in the app, whose interface is in French).
