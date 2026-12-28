# Probe only: runs every runtime on one small file. Same script on the emulator and in the ARM container.
cd "$1" || exit 1
D=$(pwd -P); rm -rf out; mkdir -p out; chmod 755 bin/*
echo "machine $(uname -m) android $(getprop ro.build.version.release 2>/dev/null)"
office() { # engine file extension expected
  e=$1; b=mailcraft-content-$e; s=$D/s-$e
  [ -f bin/$b ] && [ -f fix/$2 ] || { echo "RESULT office $e NOT RUN (no program or file)"; return; }
  rm -rf $s; mkdir -p $s; cp fix/$2 $s/in.$3; h=$(sha256sum $s/in.$3 | cut -d' ' -f1); : > out/$e.txt; t=$(date +%s)
  { echo "{\"version\":1,\"id\":1,\"method\":\"open\",\"input\":\"$s/in.$3\",\"sha256\":\"$h\",\"extension\":\"$3\",\"scratch\":\"$s\"}"
    echo '{"version":1,"id":2,"method":"extract","cursor":{"unit":0,"offset":0},"limit":4096}'
    echo '{"version":1,"id":3,"method":"render","part":0,"page":0,"width":800}'
    n=0; while [ $n -lt 60 ] && ! grep -q '"id":3' out/$e.txt; do sleep 1; n=$((n+1)); done
    for p in /proc/[0-9]*; do grep -qa "$b" $p/cmdline 2>/dev/null && grep VmHWM $p/status; done > out/$e.mem 2>/dev/null
    cp $s/.tmp* out/$e.page 2>/dev/null
    echo '{"version":1,"id":4,"method":"close"}'; } | ./bin/$b > out/$e.txt 2> out/$e.err
  x=$?; ok=BAD; grep -q "$4" out/$e.txt && grep -q '"kind":"rendered"' out/$e.txt && [ $x = 0 ] && ok=OK
  echo "RESULT office $e $ok exit=$x seconds=$(($(date +%s)-t)) memory=$(tr -s ' \t\n' ' ' < out/$e.mem) page=$(wc -c < out/$e.page 2>/dev/null)"
  [ $ok = OK ] || { cut -c1-600 out/$e.txt; head -c 600 out/$e.err; }
}
office wordcraft a.docx docx NativeWordAmber742
office gridcraft a.xlsx xlsx NativeGridTopaz318
office deckcraft a.pptx pptx NativeDeckJasper564
office pdfcraft a.pdf pdf NativePdfCobalt685
office vectorcraft a.svg svg NativeVectorOpal951
office photocraft a.psd psd '"id":2'
for x in figcraft fig; do [ -f fix/a.$x ] && { office figcraft a.$x $x '"id":2'; break; }; done
if [ -f bin/tesseract ]; then
  t=$(date +%s); ./bin/tesseract stdin stdout --oem 1 --psm 3 --tessdata-dir models -l spa+ell+eng -c tessedit_create_tsv=1 -c tessedit_create_txt=0 < fix/ocr.png > out/ocr.tsv 2> out/ocr.err
  echo "RESULT ocr exit=$? seconds=$(($(date +%s)-t))"; ./bin/tesseract --version 2>&1 | head -4; cut -f1,11,12 out/ocr.tsv | grep '^5' ; head -c 400 out/ocr.err
fi
if [ -f bin/translate-probe ]; then
  t=$(date +%s); ./bin/translate-probe esen "La factura del café vence el martes. Por favor, confirme la reunión de mañana en Málaga." "<p>Hola, <b>gracias</b> por su <a href=\"https://example.org\">mensaje</a>.</p>" > out/tr.txt 2> out/tr.err
  echo "RESULT translate exit=$? seconds=$(($(date +%s)-t))"; cat out/tr.txt; tail -c 800 out/tr.err
fi
