#!/bin/bash
# Сборка Nyx.apk (Git Bash): bash scripts/build-apk.sh [папка для готового файла]
# Java и Android SDK — в E:\Android, ключ подписи — в E:\Vibecoding\nyx\keys (потерять нельзя: без него обновление не встанет поверх).
set -eo pipefail
# сборка уступает процессор всему остальному (дети наследуют приоритет)
powershell -NoProfile -c "(Get-Process -Id $(cat /proc/$$/winpid)).PriorityClass='Idle'" || true
cd "$(dirname "$0")/.."
OUT=${1:-/e/Vibecoding/nyx/check}
export JAVA_HOME='E:\Android\jdk17' ANDROID_HOME='E:\Android\sdk' GRADLE_USER_HOME='E:\Android\gradle' NODE_ENV=production CI=1
K=/e/Vibecoding/nyx/keys
# собираем из копии с коротким путём: C++ часть иначе не влезает в 260 знаков, которые Windows разрешает пути
SRC=$(cygpath -w "$PWD")
MSYS_NO_PATHCONV=1 robocopy "$SRC" 'E:\nb' /MIR /XD "$SRC\android" 'E:\nb\android' "$SRC\.git" "$SRC\.expo" "$SRC\dist" /NFL /NDL /NJH /NJS /NP /MT:16 || [ $? -lt 8 ]
cd /e/nb
PW=$(grep '^storePassword=' $K/nyx-release.properties | cut -d= -f2- | tr -d '\r')
npx expo prebuild --platform android --clean --no-install
cd android
cat >> app/build.gradle <<'G'

// ninja из CMake не умеет пути длиннее 260 знаков: в E:\Android\sdk\cmake\3.30.5\bin лежит новый, с github.com/ninja-build/ninja
android {
    externalNativeBuild { cmake { version "3.30.5"; buildStagingDirectory "E:/nb/android/c" } }
}
G
env "ORG_GRADLE_PROJECT_android.injected.signing.store.file=E:\\Vibecoding\\nyx\\keys\\nyx-release.jks" \
    "ORG_GRADLE_PROJECT_android.injected.signing.store.password=$PW" \
    "ORG_GRADLE_PROJECT_android.injected.signing.key.alias=nyx" \
    "ORG_GRADLE_PROJECT_android.injected.signing.key.password=$PW" \
  ./gradlew.bat --no-daemon --console=plain :app:assembleRelease -PreactNativeDevServerIp=127.0.0.1 -PreactNativeArchitectures="${ARCH:-arm64-v8a}" -Porg.gradle.jvmargs="-Xmx4g -XX:MaxMetaspaceSize=1g"
cp app/build/outputs/apk/release/app-release.apk "$OUT/Nyx.apk"
ls -l "$OUT/Nyx.apk"
