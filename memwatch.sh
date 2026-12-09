OUT=${1:-memory.csv}
echo "time_s,num_procs,pss_mb" > "$OUT"
START=$(date +%s)
while true; 