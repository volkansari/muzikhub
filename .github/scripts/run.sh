#!/usr/bin/env bash
# Komutu çalıştırır. Başarısız olursa hata satırlarını ve çıktının sonunu
# GitHub "annotation" olarak yazar (loglar indirilemediğinde de görülebilsin diye).
set -o pipefail
log=$(mktemp)
"$@" 2>&1 | tee "$log"
code=${PIPESTATUS[0]}
if [ "$code" -ne 0 ]; then
  msg=$( { grep -nE "error|Error|ERROR|FAILURE|What went wrong|not found|No such" "$log" | head -40; echo "--- son satırlar ---"; tail -40 "$log"; } \
        | cut -c1-300 | awk '{gsub(/\r/,""); gsub(/%/,"%25"); printf "%s%%0A", $0}')
  echo "::error title=$1 başarısız (çıkış $code)::$msg"
fi
exit "$code"
