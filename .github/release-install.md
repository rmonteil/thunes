## Installer Thunes

| Ordinateur | Fichier à télécharger |
| --- | --- |
| Ubuntu / Debian | `Thunes_…_amd64.deb`, puis `sudo apt install ./Thunes_…_amd64.deb` |
| Mac (Intel ou Apple) | `Thunes_…_universal.dmg`, puis glisse Thunes dans Applications |
| Windows 10 ou 11 | `Thunes_…_x64-setup.exe` |

Thunes n'est pas encore signé par Apple ni par Microsoft, d'où un avertissement au premier lancement (une seule fois) :

- **Mac** : ouvre Thunes, ferme le message qui dit qu'il ne peut pas être vérifié, puis va dans **Réglages Système › Confidentialité et sécurité**, descends et clique sur **Ouvrir quand même**. Sur les macOS plus anciens, un **clic droit sur Thunes › Ouvrir** suffit. Si macOS dit que l'app est « endommagée », tape dans le Terminal : `xattr -cr /Applications/Thunes.app`.
- **Windows** : sur l'écran bleu « Windows a protégé votre ordinateur », clique sur **Informations complémentaires** puis **Exécuter quand même**.

Ensuite, Thunes se met à jour tout seul (Réglages › Préférences › Mises à jour).
