#!/bin/bash
outfile="memory.txt"
if [ "$1" != "" ]; then
    outfile=$1
fi


echo "time  num_procs  total_kb" > $outfile
echo "writing to $outfile, enter ctrl-c to stop"

while true
do
    total=0
    count=0

    # every tetris-server process | multi-process mode has one per game)
    for pid in $(pgrep tetris-server)
    do
        # pss is proportioanl set size -> this process's share of memory, in KILOBYTES
        # 2>/dev/null hides the error if a game ended just before we read it
        pss=$(grep "^Pss:" /proc/$pid/smaps_rollup 2>/dev/null | awk '{print $2}')
        total=$((total + pss))
        count=$((count + 1))
    done

    now=$(date +%s)
    echo "$now  $count  $total" >> $outfile
    sleep 1
done