#!/usr/bin/env bash
# android-5 local 66ea490d3 (F100 fade on iPhone timing + engine-all-14 007c9ee81) as a patch on the pushed head
# ea224988d: Rust boundaries, the testing engine, :player-ui's tests and lint.
set -uo pipefail
export KAERI_ANDROID_ABIS=arm64-v8a KAERI_PLAYER_NATIVE=off
fail=0
step() { local name=$1; shift; "$@"; local rc=$?; echo "STEP $name rc=$rc"; [ $rc -eq 0 ] || fail=1; return $rc; }
root=$PWD
# The patch first: engine-all-14's fake is Rust the testing engine is built from.
git apply slot-in/a5-fade-engine.patch || { echo "STEP apply rc=1"; exit 1; }
echo "STEP apply rc=0"
step boundaries tools/check-boundaries.sh
step engine android/scripts/engine.sh testing || { echo "engine failed; nothing else can run"; exit 1; }
step fonts android/scripts/fonts.sh
cd android
G="./gradlew --console=plain"
rm -rf player-ui/build/test-results
step player-ui $G :player-ui:testFixturesDebugUnitTest -Proborazzi.test.record=true --continue
step lint $G :player-ui:lintFixturesDebug
cd "$root"
# Counts from the JUnit results, per module, and every failed test by name.
python3 - <<'PY' | tee slot-counts.txt
import glob, xml.etree.ElementTree as ET, collections
per = collections.Counter(); fails = []
tot = collections.Counter()
for f in glob.glob('android/**/build/test-results/**/TEST-*.xml', recursive=True):
    r = ET.parse(f).getroot(); mod = f.split('/build/')[0]
    for k in ('tests','failures','errors','skipped'):
        n = int(r.get(k, 0)); per[(mod,k)] += n; tot[k] += n
    for tc in r.iter('testcase'):
        if tc.find('failure') is not None or tc.find('error') is not None:
            el = tc.find('failure') if tc.find('failure') is not None else tc.find('error')
            fails.append(f"{tc.get('classname')}.{tc.get('name')}: {(el.get('message') or '')[:400]}")
for mod in sorted({m for m,_ in per}):
    print(f"{mod}: tests={per[(mod,'tests')]} failed={per[(mod,'failures')]+per[(mod,'errors')]} skipped={per[(mod,'skipped')]}")
print(f"TOTAL tests={tot['tests']} failed={tot['failures']+tot['errors']} skipped={tot['skipped']}")
for t in fails: print("FAILED", t)
PY
grep -rhoE 'Lint found [0-9]+ errors?[^.]*' android/*/build/reports 2>/dev/null | sort | uniq -c | tee -a slot-counts.txt
exit $fail
