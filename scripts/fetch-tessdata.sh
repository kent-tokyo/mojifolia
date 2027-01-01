#!/usr/bin/env bash
# Download the pinned Tesseract models (Apache-2.0) for comparisons and check
# their SHA-256. mojifolia itself does not use them.
# usage: fetch-tessdata.sh [dir]   writes <dir>/fast and <dir>/best
set -euo pipefail
dir="${1:-models/tessdata}"
fetch() { # set revision name sha256
  local f="$dir/$1/$3.traineddata"
  mkdir -p "$dir/$1"
  if [ ! -f "$f" ]; then
    curl -fL --retry 6 --retry-delay 10 -o "$f.part" \
      "https://raw.githubusercontent.com/tesseract-ocr/tessdata_$1/$2/$3.traineddata"
    mv "$f.part" "$f"
  fi
  if command -v sha256sum >/dev/null; then
    echo "$4  $f" | sha256sum -c -
  else
    echo "$4  $f" | shasum -a 256 -c -
  fi
}
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 chi_sim a5fcb6f0db1e1d6d8522f39db4e848f05984669172e584e8d76b6b3141e1f730
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 chi_sim_vert 20590de84725bab69cde93bd6e8ed360a13cc5421a7e7364ddeb93e9af53d6da
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 chi_tra 529c5b5797d64b126065cd55f2bb4c7fd7b15790798091b1ff259941a829330b
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 chi_tra_vert 1df02a4b210e5c217b783819538b63e9dfe6904e2b5e53b62664f1b9f7a989d0
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 jpn 1f5de9236d2e85f5fdf4b3c500f2d4926f8d9449f28f5394472d9e8d83b91b4d
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 jpn_vert bf1e2640954691797e2dc14f38533e601b59ee37958698ae0f0b81dc6f09c71b
fetch fast 88169441a5a6de8aa40939d709b3db1ab4270774 kor 6b85e11d9bbf07863b97b3523b1b112844c43e713df8b66418a081fd1060b3b2
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d chi_sim 4fef2d1306c8e87616d4d3e4c6c67faf5d44be3342290cf8f2f0f6e3aa7e735b
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d chi_sim_vert ea672a78157199c333aa12ec4e74550077689b545df5fc770903716850c8b2e5
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d chi_tra 1aa60488574cafa69486d919284f079ca9b68fcc7f6ad8dc1ff1b318dfd97028
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d chi_tra_vert bbe518f94b9e3852109113507357bfe7e257834d88d2d1ead44178046bcd2181
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d jpn 36bdf9ac823f5911e624c30d0553e890b8abc7c31a65b3ef14da943658c40b79
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d jpn_vert 1258be6eb2a9851f18043234ad18cca13ed32690bfff62b335c898bbea371548
fetch best 62367fe704461011109aafb29855b0ebb74b6f3d kor f888d4038348a0c3d25151e7f452bda0d74ca275b18cab146798bcbb94084fff
