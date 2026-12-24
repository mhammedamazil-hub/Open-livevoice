#!/bin/bash
# temporary: shoot.sh name script scene width height [settings]; pictures of the app, made with the bench
name=$1; script=$2; scene=$3; w=$4; h=$5; extra=$6
export WINIT_X11_SCALE_FACTOR=2 LIBGL_ALWAYS_SOFTWARE=1 RUST_LOG=info
W=$((w*2)); H=$((h*2)); n=$(( (RANDOM % 400) + 100 )); export DISPLAY=:$n
Xvfb :$n -screen 0 ${W}x${H}x24 +extension GLX > /dev/null 2>&1 & x=$!
sleep 2; xsetroot -cursor_name none 2> /dev/null; rm -rf "/tmp/penlight-bench"
mkdir -p /tmp/film/$scene; cp ../.github/shots/$scene.jpg /tmp/film/$scene/1.jpg; cp ../.github/shots/$scene.jpg /tmp/film/$scene/2.jpg
target/debug/examples/bench /tmp/s/$script.json /tmp/film/$scene > /tmp/log-$name.txt 2>&1 & b=$!
sleep 6
id=$(xdotool search --name Penlight | tail -1)
xdotool windowmove $id 0 0 windowsize $id $W $H; sleep 1; xdotool windowfocus $id
m=26; [ $w -lt 760 ] && m=14
bw=$((w - 2*m)); [ $bw -gt 580 ] && bw=580
if [ $script != welcome ]; then
  sleep 2
  xdotool mousemove $(( (w/2 + bw/2 - 67) * 2 )) $(( (h - m - 36) * 2 )) click 1; sleep .3
  xdotool mousemove $((W/2)) $((H*2/5))
fi
s=$(date +%s%N)
if [ "$extra" = settings ]; then sleep 11; xdotool mousemove 1610 106 click 1; sleep .4; xdotool mousemove $(( (w-m-28)*2 )) $(( (m+28)*2 )) click 1; sleep 2; xdotool mousemove 40 $((H/2)); fi
if [ $script != welcome ] && [ -z "$extra" ] && [ $w -gt 760 ]; then
  for q in 9 12; do left=$(( q*1000 - ($(date +%s%N)-s)/1000000 )); [ $left -gt 0 ] && sleep $(printf '%d.%03d' $((left/1000)) $((left%1000))); xdotool mousemove 1610 106 click 1; sleep .2; xdotool mousemove $((W/2)) $((H*2/5)); done
fi
for t in ${times:-13 14}; do
  left=$(( t*1000 - ($(date +%s%N)-s)/1000000 )); [ $left -gt 0 ] && sleep $(printf '%d.%03d' $((left/1000)) $((left%1000)))
  import -window root /tmp/shot.png && cwebp -quiet -q 90 /tmp/shot.png -o "../.github/shots/out/$name-$t.webp"
done
kill $b $x; sleep 1
tail -c 1500 /tmp/log-$name.txt > ../.github/shots/out/$name.txt
