#!/usr/bin/env bash
# End-to-end smoke test against an empty PostgreSQL ($DATABASE_URL): CLI scenario, then the
# HTTP API (session + personal access token) and the MCP endpoint.
set -euo pipefail

BIN=${BIN:-./target/debug/evidence}
PORT=${PORT:-18080}
HOST="localhost:$PORT"
export EVIDENCE_NS=smoke

fail() { echo "FAIL: $*" >&2; exit 1; }
check() { [[ "$2" == "$3" ]] || fail "$1: expected '$3', got '$2'"; }

$BIN migrate fresh --yes
$BIN ns create smoke "Smoke test" --url "http://$HOST" >/dev/null
echo -n "smoke-password-1" | $BIN user create admin --role admin --password-stdin >/dev/null
acme=$($BIN customer put --code ACME --name "ACME s.r.o." | jq -r .id)
$BIN tag put servis --color "#e11d48" >/dev/null
global=$($BIN counter create global | jq -r .id)
$BIN template put --name label --file examples/label-60x30.svg --width-mm 60 --height-mm 30 >/dev/null
zak=$($BIN type put --code ZAK --name Zakázka --pattern "{CUST}-{YYYY}-{seq:03}" --yearly --per-customer --templates label | jq -r .id)
plc=$($BIN type put --code PLC --name PLC --pattern "A{seq:03}" --counter global --params examples/params-plc.json --parents ZAK --templates label | jq -r .id)
$BIN type put --code SEN --name Senzor --pattern "B{seq:03}" --counter global --parents PLC >/dev/null
$BIN type put --code SEN2 --name Senzor2 --pattern "B{seq:03}" >/dev/null 2>&1 && fail "same pattern on another counter accepted"
check "next number" "$($BIN type next PLC)" "A001"

year=$(date +%Y)
check "per-customer number" "$($BIN device create --type ZAK --customer ACME --tag servis | jq -r .number)" "ACME-$year-001"
check "global counter A" "$($BIN device create --type PLC --parent "ACME-$year-001" -p voltage=24 | jq -r .number)" "A001"
check "global counter B" "$($BIN device create --type SEN --parent A001 | jq -r .number)" "B002"
check "customer inherited" "$($BIN device show A001 | jq -r .customer.code)" "ACME"
$BIN device create --type SEN --parent "ACME-$year-001" >/dev/null 2>&1 && fail "parent type rule not enforced"
$BIN device label A001 | grep -q "<svg" || fail "label not rendered"
$BIN device graph A001 --svg | grep -q "<svg" || fail "graph not rendered"
$BIN counter set-value global 41 >/dev/null
check "counter override" "$($BIN type next PLC)" "A042"
$BIN counter set-value global 0 >/dev/null
check "counter reset" "$($BIN type next PLC)" "A001"
$BIN counter set-value global 2 >/dev/null
$BIN counter set-value ZAK 0 --year "$year" --customer ACME >/dev/null
check "per-customer reset" "$($BIN type next ZAK --customer ACME)" "ACME-$year-001"
$BIN counter set-value ZAK 1 --year "$year" --customer ACME >/dev/null
check "number override" "$($BIN device update B002 --new-number B002x | jq -r .number)" "B002x"
$BIN device update B002x --new-number A001 >/dev/null 2>&1 && fail "duplicate number accepted"
check "type keeps counter" "$($BIN type put --code SEN --name Senzor --pattern "B{seq:03}" --parents PLC | jq -r .counter.name)" "global"

$BIN serve --bind "127.0.0.1:$PORT" >/tmp/evidence-smoke.log 2>&1 &
SERVER=$!
trap 'kill $SERVER 2>/dev/null || true' EXIT
for _ in $(seq 50); do curl -sf "http://$HOST/api/auth/config" >/dev/null && break; sleep 0.2; done

jar=$(mktemp)
curl -sf -c "$jar" -H 'content-type: application/json' \
  -d '{"username":"admin","password":"smoke-password-1"}' "http://$HOST/api/auth/login" >/dev/null
check "devices via session" "$(curl -sf -b "$jar" "http://$HOST/api/devices" | jq .total)" "3"
token=$(curl -sf -b "$jar" -H 'content-type: application/json' \
  -d '{"name":"smoke","scope":"write"}' "http://$HOST/api/account/tokens" | jq -r .secret)
check "devices via token" "$(curl -sf -H "Authorization: Bearer $token" "http://$HOST/api/devices?customer_id=$acme" | jq .total)" "3"

mcp() { curl -sf -H "Authorization: Bearer $token" -H 'content-type: application/json' -d "$1" "http://$HOST/mcp"; }
check "mcp initialize" "$(mcp '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"smoke","version":"1"}}}' | jq -r .result.serverInfo.name)" "evidence"
created=$(mcp '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"create_device","arguments":{"type":"SEN","parent":"A001","description":"via MCP"}}}')
check "mcp create_device" "$(jq -r '.result.structuredContent.number' <<<"$created")" "B003"
check "template preview without device" "$(curl -sf -b "$jar" -H 'content-type: application/json' \
  -d '{"format":"svg","body":"<svg>{{ device.number }}</svg>"}' "http://$HOST/api/templates/preview" | grep -c "<svg>A")" "1"
check "counter preview" "$(curl -sf -b "$jar" "http://$HOST/api/counters/$global/preview?pattern=X%7Bseq:02%7D" | jq -r .next)" "X04"
check "type next number" "$(curl -sf -b "$jar" "http://$HOST/api/device-types/$zak/next-number?customer_id=$acme" | jq -r .next)" "ACME-$year-002"

# comments (anyone may comment, only the author/admin may change) & attachments (S3, when configured)
echo -n "smoke-password-2" | $BIN user create viewer --role viewer --password-stdin >/dev/null
vjar=$(mktemp)
curl -sf -c "$vjar" -H 'content-type: application/json' \
  -d '{"username":"viewer","password":"smoke-password-2"}' "http://$HOST/api/auth/login" >/dev/null
a001=$($BIN device show A001 | jq -r .id)
cid=$(curl -sf -b "$vjar" -H 'content-type: application/json' -d '{"body":"**viewer** note"}' \
  "http://$HOST/api/devices/$a001/comments" | jq -r .id)
check "viewer comment author" "$(curl -sf -b "$jar" "http://$HOST/api/comments/$cid" | jq -r .author)" "viewer"
$BIN comment add A001 "from CLI" >/dev/null
check "comment list" "$($BIN comment list A001 | jq length)" "2"
admin_cid=$($BIN comment list A001 | jq -r '.[1].id')
check "viewer cannot edit others" "$(curl -s -o /dev/null -w '%{http_code}' -b "$vjar" -X PUT -H 'content-type: application/json' \
  -d '{"body":"x"}' "http://$HOST/api/comments/$admin_cid")" "403"
check "mcp add_comment" "$(mcp '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"add_comment","arguments":{"number":"A001","text":"via MCP"}}}' | jq -r .result.structuredContent.body)" "via MCP"
if [[ -n "${EVIDENCE_S3_BUCKET:-}" ]]; then
  f=$(mktemp); echo "hello attachment" >"$f"
  att=$(curl -sf -b "$vjar" -F "file=@$f;filename=note.txt" -F "comment_id=$cid" "http://$HOST/api/devices/$a001/attachments")
  att_id=$(jq -r '.[0].id' <<<"$att")
  check "attachment content" "$(curl -sf -b "$jar" "http://$HOST/api/attachments/$att_id/content")" "hello attachment"
  check "attachment under comment" "$(curl -sf -b "$jar" "http://$HOST/api/devices/$a001/comments" | jq '.[0].attachments | length')" "1"
  $BIN attachment upload A001 examples/label-60x30.svg >/dev/null
  check "device attachments" "$($BIN attachment list A001 | jq length)" "2"
  svg_id=$($BIN attachment list A001 | jq -r '.[] | select(.file_name == "label-60x30.svg") | .id')
  check "svg never inline" "$(curl -sf -D - -o /dev/null -b "$jar" "http://$HOST/api/attachments/$svg_id/content" | grep -ci '^content-disposition: attachment')" "1"
  check "cli download" "$($BIN attachment download "$att_id")" "hello attachment"
  check "delete comment drops its files" "$(curl -s -o /dev/null -w '%{http_code}' -b "$vjar" -X DELETE "http://$HOST/api/comments/$cid")" "204"
  check "attachments after comment delete" "$($BIN attachment list A001 | jq length)" "1"
else
  echo "EVIDENCE_S3_BUCKET not set – attachments skipped"
fi

check "csv export rows" "$(curl -sf -H "Authorization: Bearer $token" "http://$HOST/api/devices/export.csv?customer_id=$acme" | wc -l | tr -d ' ')" "5"
check "csv param column" "$(curl -sf -b "$jar" "http://$HOST/api/devices/export.csv?type_id=$plc" | head -1 | grep -o 'param.voltage')" "param.voltage"
check "labels zip" "$(curl -sf -b "$jar" -H 'content-type: application/json' -d '{"device_ids":["'"$a001"'"]}' "http://$HOST/api/labels/zip" | head -c 2)" "PK"
check "labels zip by filter" "$(curl -sf -b "$jar" -H 'content-type: application/json' -d '{"filter":{"type_id":"'"$plc"'"}}' "http://$HOST/api/labels/zip" | python3 -c 'import sys,io,zipfile; print(sorted(zipfile.ZipFile(io.BytesIO(sys.stdin.buffer.read())).namelist())[0])')" "A001.svg"
check "labels need a target" "$(curl -s -o /dev/null -w '%{http_code}' -b "$jar" -H 'content-type: application/json' -d '{}' "http://$HOST/api/labels/zip")" "422"
check "unknown domain" "$(curl -s -o /dev/null -w '%{http_code}' -H 'Host: nope.example' "http://127.0.0.1:$PORT/api/auth/config")" "404"

# backup & restore: the data files of a backup taken after restoring are identical
bdir=$(mktemp -d)
$BIN ns export smoke -o "$bdir/a.zip" --with-audit >"$bdir/a.json"
next_before=$($BIN type next PLC)
$BIN device create --type PLC --parent "ACME-$year-001" -p voltage=12 >/dev/null
check "restore needs --yes" "$($BIN ns import smoke "$bdir/a.zip" | jq .restored)" "false"
check "restore" "$($BIN ns import smoke "$bdir/a.zip" --yes | jq .restored)" "true"
check "numbering continues after restore" "$($BIN type next PLC)" "$next_before"
$BIN ns export smoke -o "$bdir/b.zip" >"$bdir/b.json"
check "round trip" "$(jq -c '.checksums | with_entries(select(.key | startswith("data/")))' "$bdir/b.json")" \
  "$(jq -c '.checksums | with_entries(select(.key | startswith("data/")))' "$bdir/a.json")"
$BIN ns create smoke2 "Smoke 2" --url "http://smoke2.localhost" >/dev/null
$BIN ns import smoke2 "$bdir/a.zip" >/dev/null 2>&1 && fail "dry run over ids of another namespace accepted"
check "copy with new ids" "$($BIN ns import smoke2 "$bdir/a.zip" --yes --new-ids | jq -c '[.restored, .new_ids]')" "[true,true]"
check "copy has the devices" "$($BIN device --ns smoke2 list 2>/dev/null | awk '{print $1}' | sort | xargs)" \
  "$($BIN device list 2>/dev/null | awk '{print $1}' | sort | xargs)"
[[ "$($BIN device --ns smoke2 show A001 | jq -r .id)" != "$($BIN device show A001 | jq -r .id)" ]] || fail "copy kept the ids"
check "copy keeps the source" "$($BIN ns export smoke -o "$bdir/c.zip" | jq -c '.checksums | with_entries(select(.key | startswith("data/")))')" \
  "$(jq -c '.checksums | with_entries(select(.key | startswith("data/")))' "$bdir/b.json")"
check "backup via session" "$(curl -sf -b "$jar" "http://$HOST/api/admin/backup" | head -c 2)" "PK"
check "backup not via token" "$(curl -s -o /dev/null -w '%{http_code}' -H "Authorization: Bearer $token" "http://$HOST/api/admin/backup")" "403"
check "restore dry run" "$(curl -sf -b "$jar" -F "file=@$bdir/a.zip" "http://$HOST/api/admin/restore" | jq -c '[.restored, .problems]')" "[false,[]]"
check "restore via session" "$(curl -sf -b "$jar" -F "file=@$bdir/a.zip" "http://$HOST/api/admin/restore?dry_run=false" | jq .restored)" "true"
check "restore audited" "$($BIN audit --entity namespace | jq '[.[].action] | index("restore") != null')" "true"
if [[ -n "${EVIDENCE_S3_BUCKET:-}" ]]; then
  check "attachment file after restore" "$($BIN attachment download "$svg_id" | grep -c '<svg')" "1"
fi

echo "smoke test passed"
