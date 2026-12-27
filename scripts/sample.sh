#!/usr/bin/env bash
# Выборка: топ-N Tranco + N случайных доменов из Common Crawl
set -euo pipefail
N=${1:-5000}
CC=${2:-cc-main-2026-oct-nov-dec}
cd "$(dirname "$0")/.."
mkdir -p data
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

curl -sfL https://tranco-list.eu/top-1m.csv.zip -o "$tmp/tranco.zip"
unzip -p "$tmp/tranco.zip" > "$tmp/tranco.csv"
awk -F, -v n="$N" 'NR<=n{gsub(/\r/,""); print "top\t"$2}' "$tmp/tranco.csv" > data/top.tsv

# Reservoir sampling на лету, домены в файле записаны задом наперёд (com.example)
curl -sf --retry 3 "https://data.commoncrawl.org/projects/hyperlinkgraph/$CC/domain/$CC-domain-vertices.txt.gz" | zcat |
  awk -F'\t' -v k="$N" '
    BEGIN { srand(20261227) }
    { n++; if (n <= k) r[n] = $2; else { j = int(rand() * n) + 1; if (j <= k) r[j] = $2 } }
    END { for (i = 1; i <= k; i++) { m = split(r[i], p, "."); s = p[m]; for (q = m - 1; q >= 1; q--) s = s "." p[q]; print "random\t" s } }
  ' > data/random.tsv

awk -F'\t' '!seen[$2]++' data/top.tsv data/random.tsv > data/domains.tsv
wc -l data/domains.tsv
