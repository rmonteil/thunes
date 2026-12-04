# Thunes

Application desktop (Ubuntu en priorité) pour suivre tout son patrimoine : Livret A, PEA, CTO,
assurance vie, crypto… avec historique, répartition et, bientôt, projections par scénarios.

**Tes données restent sur ta machine.** Elles sont stockées dans une base SQLite chiffrée
(SQLCipher, AES-256) dont la clé est dérivée de ton mot de passe maître par Argon2id.
Aucun serveur, aucun compte en ligne.

## Installer (Ubuntu)

Récupère le paquet `.deb` produit par le build, puis :

```bash
sudo apt install ./Thunes_0.4.0_amd64.deb
```

Les données sont dans `~/.local/share/fr.thunes.app/` (`thunes.db` + `thunes.salt`).
Pour une sauvegarde, copie ces deux fichiers. **Le mot de passe ne peut pas être récupéré.**

## Synchronisation automatique

Menu **Connexions**. Les clés d'API sont stockées dans le coffre chiffré, jamais ailleurs.
Au déverrouillage, Thunes synchronise tout seul si la dernière synchro date de plus de 6 h ;
le bouton **Synchroniser** force une synchro.

- **Coinbase** : crée une clé « Secret API Key » sur le
  [portail développeur](https://portal.cdp.coinbase.com/projects/api-keys) avec **uniquement
  la permission View**, puis importe son fichier JSON. Thunes additionne tes soldes et les
  valorise en euros avec les taux publics de Coinbase (un seul compte « Coinbase »).
- **Banques** (BoursoBank, La Banque Postale…) via [Enable Banking](https://enablebanking.com),
  agrégateur agréé DSP2, gratuit pour ses propres comptes (« restricted production ») :
  1. crée une application *Production* (clé générée dans le navigateur → fichier `.pem`) avec une
     URL de retour https, par exemple `https://localhost/thunes` ;
  2. active-la en liant tes propres comptes ;
  3. dans Thunes : identifiant + `.pem`, choix de la banque, connexion sur le site de la banque,
     puis colle l'adresse de la page de retour (elle contient le code d'autorisation).

  L'autorisation bancaire dure jusqu'à 180 jours (selon la banque) ; Thunes indique quand il faut
  reconnecter. Yomoni n'a pas d'accès DSP2 pour l'assurance vie : elle reste en saisie manuelle.

  **Opérations** : au premier branchement, Thunes demande à la banque **tout l'historique
  qu'elle accepte de fournir** (stratégie « longest » d'Enable Banking, pages lues jusqu'au
  bout), puis seulement les derniers jours à chaque synchro. La DSP2 ne garantit que 90 jours ;
  la plupart des banques donnent davantage au premier consentement (souvent 13 à 24 mois). Le
  bouton **Tout l'historique** relance cette récupération complète. Avec le solde du jour, Thunes
  reconstitue le solde de chaque fin de mois passée (valeurs « historique », jamais à la place
  d'une valeur saisie ou importée). Une opération déjà importée d'un relevé est reconnue (même
  montant à 4 jours près) et n'est pas comptée deux fois.

## Opérations

Menu **Opérations** : tout l'historique des comptes, filtrable par personne (barre du
périmètre), compte, catégorie, période, sens, montant et texte (libellé, bénéficiaire, note).
Revenus, dépenses, épargne et reste du filtre choisi ; graphiques par mois, par catégorie et
tendances des principaux postes ; principaux bénéficiaires et plus grosses dépenses ; couverture
de l'historique par compte avec les **mois manquants** (relevés à importer). La catégorie de
chaque opération se change d'un clic, seule ou par lot, et peut devenir une règle (« toujours
classer ce libellé ainsi »). Les virements entre ses propres comptes sont neutres et masqués.

## Valeur et montant versé

Pour chaque compte, la **valeur** est l'encours du jour (plus-values comprises). Pour les
placements (PEA, CTO, assurance vie, PER, crypto…), tu peux aussi saisir le **total versé** :
Thunes affiche alors la plus-value latente (valeur − versé) et la performance, par compte et au
total. Le dernier versé connu est reporté sur les valeurs suivantes, y compris celles des synchros.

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

## Importer un relevé

Menu **Imports** : dépose un fichier (ou des dizaines d'un coup), Thunes le lit et te montre un aperçu. **Rien n'est
enregistré avant que tu cliques sur « Enregistrer »**, et chaque import peut être annulé ensuite.

| Fichier | Ce qui est repris |
| --- | --- |
| OFX (BoursoBank, La Banque Postale) | opérations + solde exact de fin de période (le plus fiable) |
| CSV BoursoBank / La Banque Postale / autre banque | opérations + solde (colonnes reconnues par leur nom) |
| CSV « date ; valeur ; versé » | une valeur par ligne (utile pour un historique tapé à la main) |
| PDF relevé de compte (BoursoBank, La Banque Postale, autres banques) | opérations + ancien et nouveau solde, compte par compte pour un relevé multi-comptes |
| PDF relevé Yomoni / assurance vie | valeur du contrat, total versé |

L'écran de contrôle signale :
- les **doublons** (opérations déjà importées, même depuis un autre format) ;
- la **cohérence des soldes** : soldes du fichier recalculés au centime à partir des opérations,
  ou ancien solde − débits + crédits = nouveau solde pour un relevé PDF ;
- les **écarts avec tes données** : une valeur déjà saisie ou synchronisée qui diffère n'est pas
  écrasée par défaut, c'est toi qui tranches ;
- les dates supposées, les montants candidats multiples, les dates dans le futur.

**Import en masse** : dépose tous tes relevés PDF d'un coup. Chaque relevé est contrôlé
(ancien solde + opérations = nouveau solde, au centime), les opérations présentes sur deux
relevés qui se chevauchent ou déjà reçues de la banque sont écartées, et les relevés d'un même
numéro de compte vont au même compte. Les relevés en erreur ne sont pas cochés d'office.

Lecture des PDF : Thunes lit la position du texte pour savoir si un montant est dans la colonne
Débit ou Crédit, recolle les libellés écrits sur plusieurs lignes et complète l'année des dates
« jj/mm ». Sans colonnes lisibles, le sens est déduit du libellé puis corrigé pour retomber sur
le nouveau solde. Pour vérifier un relevé sans rien enregistrer :
`cargo run --example lire_releve -- releve.pdf` (`DETAIL=1` affiche chaque opération).

À partir des opérations, Thunes reconstitue le solde à chaque fin de mois. Pour chaque montant
repris d'un PDF, la phrase du document qui le justifie est affichée.

## Architecture

```
crates/thunes-core/   Cœur métier en Rust pur, sans Tauri : coffre chiffré, modèle,
                      migrations, calculs du tableau de bord. Testé avec `cargo test`.
crates/thunes-sync/   Clients Coinbase et Enable Banking (JWT signés localement),
                      testés contre un faux serveur HTTP.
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

## Projections

Menu **Projections**. Chaque scénario définit un horizon, l'inflation, un objectif éventuel, les
versements mensuels par enveloppe et, si besoin, les hypothèses de rendement et de volatilité.
Thunes simule 3 000 trajectoires de marché (loi log-normale mensuelle, facteur de marché commun
aux actifs risqués) et affiche la médiane, les fourchettes 50 % et 80 %, la probabilité
d'atteindre l'objectif et la valeur nette d'impôts si tout était retiré, calculée trajectoire
par trajectoire. Fiscalité 2026 : PEA 18,6 % après 5 ans (31,4 % avant), compte-titres, crypto et
livrets bancaires 31,4 %, PEL/CEL 30 %, assurance vie 17,2 % + 7,5 % au-delà de 4 600 € de gains
après 8 ans (12,8 % au-delà de 150 000 € de primes, 30 % avant 8 ans), PER : versements déduits
imposés à la tranche choisie + 31,4 % sur les gains. L'ancienneté et les frais de chaque compte
viennent des Indicateurs. Livret A, LDDS, LEP et CEL suivent l'inflation du scénario ; au plafond
(Livret A 22 950 €, PEA 150 000 €…), les versements basculent vers l'enveloppe choisie.
L'immobilier est projeté en valeur brute, moins le capital restant dû du crédit.
Les variantes (« + Variante ») se comparent sur un même graphique. Les scénarios sont
enregistrés dans le coffre chiffré.

## Compte commun

Menu **Compte commun**. Chaque mois, chacun saisit ses revenus (pré-remplis depuis le mois
précédent ou le profil des Indicateurs), on fixe le budget du compte commun et Thunes calcule le
virement de chacun : au prorata des revenus, à parts égales, en parts fixes (ex. 70/30) ou à
« reste à vivre égal ». Option : déduire le solde déjà présent au-delà d'un matelas. Chaque
virement est arrondi à l'unité supérieure choisie. Les mois enregistrés forment l'historique ;
un crédit du même montant (à 1 € près) sur le compte est repéré comme « reçu ».

À l'ouverture de l'écran, la connexion bancaire du compte commun est synchronisée. Le **budget
conseillé** vient des dépenses réelles du compte (opérations synchronisées ou importées, virements
internes et versements des membres exclus) : moyenne pondérée des 6 derniers mois, tendance
récente (±10 % au plus), saisonnalité (même mois l'an dernier, pour moitié) et une marge d'une
demi-variabilité mensuelle (15 % au plus), arrondi à 10 €. Il signale aussi un surplus ou un
dépassement récurrent par rapport aux budgets passés.

## Feuille de route

1. ✅ Socle et vue patrimoine : coffre chiffré, comptes, saisie des valeurs, tableau de bord.
2. ✅ Import vérifié : OFX/CSV/PDF BoursoBank, Banque Postale, Yomoni, avec écran de contrôle.
3. ✅ Projections : versements, rendements, inflation, fiscalité, scénarios et Monte-Carlo.
4. ✅ Synchro automatique : API Coinbase et banques via Enable Banking.
5. ✅ Historique complet des opérations : synchro de tout l'historique bancaire, page Opérations,
   import en masse de relevés PDF (v0.9.0).
