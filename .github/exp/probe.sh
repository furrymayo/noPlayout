#!/bin/bash
# Probe one variant of the renderer cold start on a fresh macos-x64 runner (t_2f6fec76 experiment).
# Usage: probe.sh <variant> ; expects probe.tar in $PWD.
set -u
variant=$1
mkdir -p p out
tar -C p -xf probe.tar
real="$PWD/p/noplayout-renderer.app/Contents/MacOS/noplayout-renderer"
case "$variant" in
  base|execfirst) extra="" ;;
  noclone) extra="--disable-features=MacAppCodeSignClone" ;;
  nogpu) extra="--disable-gpu --disable-gpu-compositing" ;;
  *) echo "unknown variant $variant"; exit 2 ;;
esac
printf '#!/bin/bash\nexec "%s" "$@" %s\n' "$real" "$extra" > p/wrap.sh
chmod +x p/wrap.sh
sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize
uptime
if [ "$variant" = execfirst ]; then
  s=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
  "$real" >/dev/null 2>&1
  e=$(perl -MTime::HiRes=time -e 'printf "%.3f", time')
  echo "PROBE $variant bare-exec $(perl -e "printf '%d', ($e-$s)*1000") ms"
fi
for i in 1 2 3; do
  NOPLAYOUT_RENDERER="$PWD/p/wrap.sh" ./p/noplayout-engine --self-test > "out/run$i.txt" 2>&1
  rc=$?
  hello=$(grep -o 'renderer: hello .*' "out/run$i.txt" | head -1)
  su=$(grep -o 'start-up framework.*' "out/run$i.txt" | head -1)
  gpu=$(grep -c 'Exiting GPU process' "out/run$i.txt")
  echo "PROBE $variant run$i rc=$rc | $hello | $su | gpu-exits=$gpu"
done
log show --last 3m --style compact --predicate 'process == "syspolicyd" || process == "XprotectService" || process == "amfid"' > out/policy.log 2>/dev/null
echo "PROBE $variant policy-log-lines $(wc -l < out/policy.log)"
grep -i 'noplayout\|assess\|scan' out/policy.log | head -20
echo "--- run1 full"
cat out/run1.txt
