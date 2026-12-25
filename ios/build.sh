#!/bin/zsh
# build.sh [ENDEREÇO]        build/Bingo.ipa sem assinatura (o AltStore assina ao instalar)
# build.sh sim [ENDEREÇO]    build/sim-app/Bingo.app para o simulador
# ENDEREÇO é o do orquestrador que vem preenchido, por exemplo http://192.168.0.10:8787
# CAST_APP=código no ambiente    a TV abre a nossa página em vez de receber imagens (registro no console do Google Cast)
# Usa `swift build` porque o xcodebuild exige baixar a plataforma iOS inteira.
set -e; cd ${0:A:h}; out=${PWD:h}/build
if [[ $1 == sim ]]; then shift; kind=sim sdk=iphonesimulator triple=arm64-apple-ios17.0-simulator config=debug app=$out/sim-app/Bingo.app
else kind=ios sdk=iphoneos triple=arm64-apple-ios17.0 config=release app=$out/ipa/Payload/Bingo.app; fi
mkdir -p $out; made=$out/$kind/$config
swift build --scratch-path $out/$kind --sdk $(xcrun --sdk $sdk --show-sdk-path) --triple $triple -c $config > $out/$kind.log 2>&1 || { tail -40 $out/$kind.log; exit 1; }
rm -rf $app; mkdir -p $app
cp $made/Bingo $app/
cp -R $made/*.bundle $made/GoogleCast.framework/*.bundle $app/
cp -R ../web $app/web
cp Info.plist icons/*.png $app/
plutil -insert BingoServer -string "$1" $app/Info.plist
if [[ -n $CAST_APP ]]; then
  plutil -insert CastReceiver -string $CAST_APP $app/Info.plist
  plutil -insert NSBonjourServices.0 -string _$CAST_APP._googlecast._tcp $app/Info.plist
fi
if [[ $kind == ios ]]; then
  plutil -insert CFBundleSupportedPlatforms -json '["iPhoneOS"]' $app/Info.plist
  strip -x $app/Bingo
  (cd $out/ipa && rm -f ../Bingo.ipa && zip -qr ../Bingo.ipa Payload)
  ls -lh $out/Bingo.ipa
else codesign -s - -f $app 2>/dev/null; print $app; fi
