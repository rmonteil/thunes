# Thunes

Application desktop (Ubuntu en priorité) pour suivre tout son patrimoine : Livret A, PEA, CTO,
assurance vie, crypto… avec historique, répartition, budget, projections par scénarios et
transmission.

**Tes données restent sur ta machine.** Elles sont stockées dans une base SQLite chiffrée
(SQLCipher, AES-256) dont la clé est dérivée de ton mot de passe maître par Argon2id.
Aucun serveur, aucun compte en ligne.

## Organisation de l'application

Un menu à deux niveaux, toujours visible : chaque page a une seule place, un titre et, dessous,
la question à laquelle elle répond. Le plan vit dans `src/lib/pages.ts` (menu, fil d'Ariane,
palette Ctrl+K).

- **Accueil** : patrimoine net, épargne, prochaine échéance (chaque carte mène à sa page),
  « Ce qu'il manque » (taux de complétude et points à compléter, chacun avec sa passerelle ;
  « Tout voir » pour la liste complète) et santé financière (score, taux d'épargne, précaution,
  endettement, indépendance, ce qu'il faut retenir).
- **Patrimoine** › *Vue d'ensemble* (valeur nette, évolution, répartition), *Mes comptes*
  (comptes groupés par type, performance et frais, banques), *Immobilier et crédits* (biens et
  prêts en cours), *Crypto* (positions, historique, impôts). Un clic sur un compte ou un bien ouvre
  sa fiche sur le côté.
- **Budget** › *Vue d'ensemble* (réel comparé au budget prévu, bouton « Mon budget »),
  *Opérations*, *Salaire, factures et impôts* (bulletins de paie, ou factures d'indépendant : encaissements,
  URSSAF, versement libératoire, seuils micro et TVA), *Compte commun*.
- **Objectifs** › *Mon plan d'épargne* (indépendance financière, autonomie, capacité d'emprunt,
  ordre d'épargne), *Projections* (scénarios), *Plafonds et échéances*.
- **Famille** › *Mon foyer* (personnes, titulaires), *Assurances vie* (clauses bénéficiaires),
  *Donations*, *Succession*.
- **Réglages** › sources et connexions, catégories, hypothèses, sauvegarde et sécurité,
  apparence et menu.

Le menu s'adapte au foyer : Crypto n'apparaît qu'avec un compte crypto, Immobilier avec un bien
ou un crédit, Compte commun avec un compte courant à plusieurs titulaires, Assurances vie avec
un contrat, Donations et Succession avec un proche dans le foyer. « Afficher les pages masquées »
(ou Réglages › Apparence et menu) montre tout ; Ctrl+K trouve toujours toutes les pages.

Grammaire de navigation : une **page** s'ouvre depuis le menu et a un fil d'Ariane ; seule une
**fiche** (compte, bien, personne) s'ouvre sur le côté ; un seul style d'onglets dans une page.
Le bouton **Retour** (ou Alt+←, ou le bouton « précédent » de la souris) ramène à la page
d'avant, même après une passerelle. L'import des relevés est une page (Ctrl+I).

Le bouton **+ Ajouter** (Ctrl+N) part des événements de vie : « J'ai reçu ma paie », « J'ai
reçu un relevé », « J'ai ouvert un compte », « J'achète un bien », « J'ai reçu mon avis
d'impôt », « J'ai fait une donation », « Ma famille change »… et ouvre le bon formulaire au bon
endroit. Un fichier déposé n'importe où dans la fenêtre part à l'import.

Le **taux d'épargne** affiché partout est le même : mesuré sur les opérations dès 3 mois
d'historique, sinon sur l'évolution du patrimoine, sinon d'après le budget prévu ; l'écran dit
toujours d'où il vient. Les dépenses retenues (indépendance financière, précaution) suivent la
même règle.

Pour essayer sans ses données : `cargo run -p thunes-core --example demo_vault -- ~/.local/share/fr.thunes.app`
crée un coffre de démonstration (mot de passe `demo1234`) ; à ne lancer que si aucun coffre
n'existe encore à cet endroit.

## Installer

Les installeurs de chaque version sont sur la page
[Releases](https://github.com/rmonteil/thunes/releases/latest) : `.deb` pour Ubuntu, `.dmg` pour
Mac (Intel et Apple Silicon), `-setup.exe` pour Windows 10 et 11. Ensuite, Thunes se met à jour tout seul.

```bash
sudo apt install ./Thunes_0.90.0_amd64.deb   # Ubuntu
```

**Mac et Windows : app non signée.** Les versions Mac et Windows ne sont pas signées par Apple
(compte développeur à 99 $/an) ni par Microsoft : le système prévient au premier lancement.

- Mac : ouvre Thunes, ferme le message, puis **Réglages Système › Confidentialité et sécurité ›
  Ouvrir quand même** (sur les macOS plus anciens : clic droit sur Thunes › Ouvrir). Si macOS
  dit l'app « endommagée » : `xattr -cr /Applications/Thunes.app` dans le Terminal.
- Windows : écran « Windows a protégé votre ordinateur » › **Informations complémentaires ›
  Exécuter quand même**.

Lecture des scans et photos (OCR, facultatif, sur l'ordinateur) : installée avec le `.deb` sous
Ubuntu ; sur Mac `brew install tesseract tesseract-lang poppler` ([Homebrew](https://brew.sh)) ;
sous Windows, Tesseract de l'[université de Mannheim](https://github.com/UB-Mannheim/tesseract/wiki)
(cocher « French ») et `winget install -e --id oschwartz10612.Poppler`.

Les données sont dans le dossier de l'app : `~/.local/share/fr.thunes.app/` (Ubuntu),
`~/Library/Application Support/fr.thunes.app/` (Mac), `%APPDATA%\fr.thunes.app\` (Windows).
Pour une sauvegarde, utilise Réglages › Sauvegarde et sécurité. **Le mot de passe ne peut pas être récupéré.**

## Synchronisation automatique

Réglages › **Sources de données**. Les clés d'API sont stockées dans le coffre chiffré, jamais ailleurs.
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

  **Comptes ignorés** : certaines banques (BoursoBank notamment) présentent les cartes à débit
  différé comme des comptes. Thunes les reconnaît (type DSP2 `CARD`, libellé « Carte », « Visa »…,
  numéro masqué) et les ignore d'office : leurs achats sont déjà comptés par le prélèvement
  mensuel sur le compte courant. Dans Réglages › Sources de données, chaque connexion liste les
  comptes transmis : « Ignorer » retire un compte et son historique et la synchro ne le recrée
  plus ; « Suivre » le réimporte entièrement. Supprimer un compte synchronisé l'ignore aussi.

  **Opérations** : au premier branchement, Thunes demande à la banque **tout l'historique
  qu'elle accepte de fournir** (stratégie « longest » d'Enable Banking, pages lues jusqu'au
  bout), puis seulement les derniers jours à chaque synchro. La DSP2 ne garantit que 90 jours ;
  la plupart des banques donnent davantage au premier consentement (souvent 13 à 24 mois). Le
  bouton **Tout l'historique** relance cette récupération complète. Avec le solde du jour, Thunes
  reconstitue le solde de chaque fin de mois passée (valeurs « historique », jamais à la place
  d'une valeur saisie ou importée). Une opération déjà importée d'un relevé est reconnue (même
  montant à 4 jours près) et n'est pas comptée deux fois.

## Rappels et arrière-plan

Réglages › **Rappels et arrière-plan** (tout est facultatif et se désactive là).

- **Rappels** : notifications du bureau tirées de « Ce qu'il manque » (pas de second moteur).
  Rubrique « À faire bientôt » : versement PER avant le 31 décembre (avec le plafond de l'avis
  d'impôt), déclaration de revenus et des cryptos (2086, 3916-bis) d'avril à juin, 8 ans d'une
  assurance vie et 5 ans d'un PEA (sur une date d'ouverture saisie). S'y ajoutent les points déjà
  suivis : sauvegarde, accord bancaire à renouveler, connexion en erreur, relevés à importer,
  travail à reprendre, bulletins à vérifier. Pas de notification entre 21 h et 8 h, un même point
  au plus tous les 14 jours ; « C'est fait » ou « Ignorer » l'arrête. Un clic rouvre Thunes sur
  « Ce qu'il manque ».
- **Barre système** : fermer la fenêtre garde Thunes dans la barre (ouvrir, synchroniser,
  verrouiller, quitter). Sous Ubuntu, l'icône passe par AppIndicator (`libayatana-appindicator3-1`,
  dépendance du paquet) ; sans elle, fermer quitte comme avant.
- **Synchro en arrière-plan** : toutes les 6, 12 ou 24 h (les banques limitent à 4 accès par jour
  sans l'utilisateur), y compris fenêtre fermée.
- **Lancement à l'ouverture de session** : Thunes démarre caché (`--minimized`), coffre verrouillé.
- **Coffre chiffré** : sa clé n'existe qu'en mémoire après le mot de passe. Fenêtre fermée avec la
  synchro en arrière-plan, le coffre reste ouvert tant que Thunes tourne ; sans elle, fermer la
  fenêtre verrouille. Coffre verrouillé, Thunes ne lit rien : il garde en clair
  `rappels.json` (les **dates** des prochains rappels, sans sujet ni montant, rejouées depuis
  « Ce qu'il manque » aux 62 jours suivants) et `arriere-plan.json` (les interrupteurs), et dit
  seulement « un rappel t'attend ».

## Assistant IA local (facultatif)

Désactivé par défaut. Une fois activé (page « Assistant », ou Réglages › Préférences), on pose ses
questions en français (« combien j'ai dépensé en restaurants en novembre ? »).

- **Tout reste sur l'ordinateur** : le modèle tourne dans [Ollama](https://ollama.com) (licence MIT,
  `http://127.0.0.1:11434`) ou un serveur compatible OpenAI comme `llama-server` de
  [llama.cpp](https://github.com/ggml-org/llama.cpp) (port 9931 par défaut) ou LM Studio. Thunes refuse
  toute adresse hors de la boucle locale et n'utilise jamais de proxy pour ces appels.
- **Des faits, pas d'invention** : le modèle n'a accès qu'à des outils en lecture seule qui appellent les
  mêmes commandes que les écrans (patrimoine, budget, opérations filtrées, impôt, PER, salaire, revenus du
  patrimoine, projets, retraite, bourse, crypto, transmission, à faire) et à une calculatrice exacte.
  Chaque nombre de la réponse est comparé aux données lues ; ceux qu'on ne retrouve pas sont affichés
  « à vérifier ». Chaque réponse liste ses sources, cliquables vers la page concernée.
- **Rien n'est écrit** : l'assistant ne modifie rien, la conversation reste en mémoire et disparaît au
  verrouillage.
- Modèles conseillés (appel d'outils, licence Apache 2.0) : `qwen3.5:9b` (6,6 Go), `qwen3.5:4b` (4,0 Go)
  pour un petit ordinateur, `ministral-3:8b` (6,0 Go). Un modèle sans appel d'outils est refusé.

## Opérations

Budget › **Opérations** : tout l'historique des comptes, filtrable par personne (barre du
périmètre), compte, catégorie, période, sens, montant et texte (libellé, bénéficiaire, note),
exportable en CSV. Les analyses (par mois, par poste, tendances, bénéficiaires) sont dans
Budget › Vue d'ensemble, et un clic sur un mois ou un poste ouvre les opérations correspondantes.
La couverture de l'historique par compte, avec les **mois manquants**, est dans Réglages ›
Sources de données. Sur un compte commun, une personne seule voit sa quote-part. La catégorie de
chaque opération se change d'un clic, seule ou par lot, et peut devenir une règle (« toujours
classer ce libellé ainsi »). Les virements entre ses propres comptes sont neutres et masqués.

**Règles de catégorisation** (Réglages › Catégories, ou « Créer une règle… » depuis une
opération) : le libellé ou le bénéficiaire *contient*, *commence par*, *finit par*, *est
exactement* ou *contient le mot* un texte (sans tenir compte des majuscules ni des accents),
avec en option un sens (entrées / sorties), un montant exact ou une fourchette, un compte et
une exception (« sauf si contient… »). Un aperçu montre, avant d'enregistrer, les opérations
trouvées et leur catégorie avant / après. Quand plusieurs règles s'appliquent, la plus précise
gagne ; une catégorie choisie à la main passe avant toutes les règles, sauf si on demande de
reclasser ces opérations aussi. Les anciennes règles restent valables (« contient »).

## Valeur et montant versé

Pour chaque compte, la **valeur** est l'encours du jour (plus-values comprises). Pour les
placements (PEA, CTO, assurance vie, PER, crypto…), tu peux aussi saisir le **total versé** :
Thunes affiche alors la plus-value latente (valeur − versé) et la performance, par compte et au
total. Le dernier versé connu est reporté sur les valeurs suivantes, y compris celles des synchros.

## Lignes de bourse (PEA, PEA-PME, compte-titres)

Facultatif : dans la fiche d'un PEA ou d'un compte-titres, la rubrique **Lignes du portefeuille**
accepte des titres (nom, mnémonique ou code ISIN, contrôlé par sa clé), leur quantité et leur prix
de revient. La valeur du compte se calcule alors chaque jour : quantités × derniers cours +
espèces (une valeur saisie à la main le jour même reste prioritaire).

- **Cours** : Yahoo Finance (recherche par ISIN, historique quotidien, sans clé), convertis en euros
  avec les taux BCE, en cache dans le coffre (`security_prices`), une fois par jour. Un cours
  introuvable se saisit à la main ; ceux des avis d'opéré servent aussi.
- **Import** : avis d'opéré et relevés de coupons BoursoBank (PDF, plusieurs à la fois), ou CSV de
  positions (ISIN, quantité, PRU). Aperçu avant enregistrement : quantités avant → après, PRU au prix
  moyen pondéré frais compris, opérations déjà connues ignorées. Les dividendes sont gardés
  (`security_txs`, type `dividende`) pour le suivi des revenus passifs.
- **Répartition** (Patrimoine › Mes comptes) : régions, pays, secteurs et frais courants des fonds.
  Catalogue intégré des ETF et actions courants (`securities/catalog.rs`) ; un fonds prend la
  répartition de l'indice qu'il suit.
- **Comparé à…** : les mêmes versements, aux mêmes dates, placés sur un Livret A (taux officiels
  depuis 2008), indexés sur l'inflation (Insee) ou investis dans un ETF MSCI World (iShares Core,
  en euros) : valeur et rendement annualisé (TRI), par compte et au total.

## Revenus passifs

**Budget › Revenus passifs** répond à « combien mon patrimoine me rapporte-t-il sans travailler ? ».

- **Intérêts des livrets** calculés comme les banques : par quinzaine (1er-15, 16-fin du mois), un
  versement rapporte à partir de la quinzaine suivante, un retrait cesse de rapporter dès le début de
  la sienne, intérêts versés le 31 décembre. Taux historiques du Livret A/LDDS et du LEP, CEL aux
  deux tiers du Livret A, PEL au taux de son année d'ouverture (et à 0 après 15 ans), taux saisi
  sur la fiche pour un livret bancaire ou un Livret jeune. Le solde vient des opérations du livret,
  sinon de ses valeurs successives ; les intérêts lus sur le relevé de fin d'année font foi.
- **Loyers** : opérations classées « Loyers » (ou « LOYER » reçu quand le foyer loue un bien),
  sinon le loyer du budget. **Dividendes** : avis BoursoBank (`security_txs`), puis opérations
  classées « Dividendes » sans doublon, sinon le budget.
- Vue par mois (intérêts acquis), par année (année en cours estimée au 31 décembre) et projection
  sur 10 ans sans nouveau versement ; part des dépenses de référence couverte, comparée au revenu
  « possible » du plan (règle des 4 %), et conseils (date limite de versement de la quinzaine,
  livret sous l'inflation, intérêts imposés, loyer introuvable).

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

**+ Ajouter › Importer un relevé** (ou Ctrl+I) : dépose un fichier (ou des dizaines d'un coup), Thunes le lit et te montre un aperçu. **Rien n'est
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
- **Crédit** : un ou plusieurs prêts par bien (prêt bancaire, PTZ, prêt employeur, in fine), avec
  un vrai tableau d'amortissement : à chaque échéance, capital, intérêts et assurance emprunteur
  (taux sur le capital emprunté ou restant dû, ou montant mensuel, quotité par emprunteur), différé
  partiel ou total, paliers, frais de dossier et de garantie, remboursements anticipés (même
  mensualité ou même durée), TAEG. Le tableau de la banque (PDF, CSV ou texte) s'importe : Thunes
  repère lui-même les colonnes (capital, intérêts, assurance, restant dû), contrôle que chaque ligne
  s'enchaîne et montre ce qu'il a lu avant d'enregistrer ; il fait alors foi échéance par échéance.
- Le capital remboursé enrichit (il compte comme épargne) ; les **intérêts et l'assurance sont des
  coûts** : ils restent des dépenses dans le budget et le taux d'épargne, y compris quand
  l'échéance est lue dans les relevés de compte.

## Projections

Objectifs › **Projections**. Chaque scénario définit un horizon, l'inflation, un objectif éventuel, les
versements mensuels par enveloppe et, si besoin, les hypothèses de rendement et de volatilité.
Thunes simule 3 000 trajectoires de marché (loi log-normale mensuelle, facteur de marché commun
aux actifs risqués) et affiche la médiane, les fourchettes 50 % et 80 %, la probabilité
d'atteindre l'objectif et la valeur nette d'impôts si tout était retiré, calculée trajectoire
par trajectoire. Fiscalité 2026 : PEA 18,6 % après 5 ans (31,4 % avant), compte-titres, crypto et
livrets bancaires 31,4 %, PEL/CEL 30 %, assurance vie 17,2 % + 7,5 % au-delà de 4 600 € de gains
après 8 ans (12,8 % au-delà de 150 000 € de primes, 30 % avant 8 ans), PER : versements déduits
imposés à la tranche choisie + 31,4 % sur les gains. L'ancienneté et les frais de chaque compte
viennent de la fiche de chaque compte ; l'inflation suit l'hypothèse générale (Réglages) sauf si le scénario en fixe une. Livret A, LDDS, LEP et CEL suivent l'inflation du scénario ; au plafond
(Livret A 22 950 €, PEA 150 000 €…), les versements basculent vers l'enveloppe choisie.
L'immobilier est projeté en valeur brute, moins le capital restant dû du crédit, qui suit le tableau
d'amortissement (différé, paliers, remboursements anticipés compris).
Les variantes (« + Variante ») se comparent sur un même graphique. Les scénarios sont
enregistrés dans le coffre chiffré.

## Compte commun

Budget › **Compte commun**. Chaque mois, chacun saisit ses revenus (pré-remplis depuis le mois
précédent ou le budget prévu), on fixe le budget du compte commun et Thunes calcule le
virement de chacun : au prorata des revenus, à parts égales, en parts fixes (ex. 70/30) ou à
« reste à vivre égal ». Option : déduire le solde déjà présent au-delà d'un matelas. Chaque
virement est arrondi à l'unité supérieure choisie. Les mois enregistrés forment l'historique ;
un crédit du même montant (à 1 € près) sur le compte est repéré comme « reçu ».

Le **budget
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
6. ✅ Refonte après audits métier et UX : cinq écrans sans doublon, budget réel et prévu réunis,
   taux d'épargne unique, palette Ctrl+K, frais et ancienneté dans la fiche du compte (v0.10.0).
7. ✅ Comptes ignorés à la synchro : les cartes à débit différé sont écartées d'office, chaque
   compte transmis par la banque peut être ignoré ou de nouveau suivi, et un compte synchronisé
   supprimé n'est plus recréé (v0.11.0).
8. ✅ Navigation simplifiée (v0.29.0) : menu à deux niveaux, accueil, fil d'Ariane et bouton
   Retour, menu adapté au foyer, bouton « + » par événement de vie.
