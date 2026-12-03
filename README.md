# Thunes

Application desktop (Ubuntu en priorité) pour suivre tout son patrimoine : Livret A, PEA, CTO,
assurance vie, crypto… avec historique, répartition et, bientôt, projections par scénarios.

**Tes données restent sur ta machine.** Elles sont stockées dans une base SQLite chiffrée
(SQLCipher, AES-256) dont la clé est dérivée de ton mot de passe maître par Argon2id.
Aucun serveur, aucun compte en ligne.

## Installer (Ubuntu)

Récupère le paquet `.deb` produit par le build, puis :

```bash
sudo apt install ./Thunes_0.1.0_amd64.deb
```

Les données sont dans `~/.local/share/fr.thunes.app/` (`thunes.db` + `thunes.salt`).
Pour une sauvegarde, copie ces deux fichiers. **Le mot de passe ne peut pas être récupéré.**

## Développer

Prérequis : Rust stable, Node 22, pnpm, et les dépendances système de Tauri :

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential libxdo-dev libssl-dev \
  libayatana-appindicator3-dev librsvg2-dev
pnpm install
pnpm tauri dev        # lance l'app en mode développement
cargo test --workspace  # tests du cœur métier
pnpm tauri build      # produit .deb et .AppImage dans target/release/bundle/
```

## Architecture

```
crates/thunes-core/   Cœur métier en Rust pur, sans Tauri : coffre chiffré, modèle,
                      migrations, calculs du tableau de bord. Testé avec `cargo test`.
src-tauri/            Couche Tauri 2 : expose le cœur à l'interface via des commandes.
src/                  Interface SvelteKit (Svelte 5) + ECharts.
```

- Les montants sont stockés en **centimes entiers**, jamais en flottants.
- Chaque compte a des **valorisations datées**. Entre deux relevés, la dernière valeur connue
  est reportée. Un compte clôturé ne compte plus après son dernier relevé.

### Immobilier

- Chaque bien a une fiche : type, usage, commune, surface, prix et frais d'achat, quote-part
  détenue et crédit éventuel. Il compte dans le patrimoine pour
  `(valeur − capital restant dû) × quote-part`.
- **Valeur estimée** : prix d'achat × évolution du prix médian au m² de la commune (ou du
  département si la commune a trop peu de ventes), tirée des ventes réelles DVF publiées sur
  data.gouv.fr. Une valeur saisie à la main (estimation d'agence…) sert de nouveau point de départ.
- Les fichiers DVF sont téléchargés à la demande par département ; seules les statistiques
  agrégées sont gardées, dans le coffre chiffré.
- **Plus-value** brute et nette : exonération de la résidence principale, forfaits 7,5 % / 15 %,
  abattements pour durée de détention, IR 19 %, prélèvements sociaux 17,2 %, surtaxe au-delà de 50 000 €.

## Feuille de route

1. ✅ Socle et vue patrimoine : coffre chiffré, comptes, saisie des valeurs, tableau de bord.
2. Import vérifié : CSV/PDF BoursoBank, Banque Postale, Yomoni, avec écran de contrôle.
3. Projections : versements, rendements, inflation, fiscalité, scénarios et Monte-Carlo.
4. Synchro automatique : API Coinbase et agrégateur bancaire.
