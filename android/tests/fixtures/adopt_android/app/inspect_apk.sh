#!/bin/sh
set -eu
apk="$1"
app_id="$2"
lib="$3"
abis="$4"
readelf="$5"
min_sdk="$6"
label="$7"
asset="$8"
activity="$9"
symbol="${10}"
aapt="${DX_AAPT:?inspect_apk: DX_AAPT names the aapt binary}"
apksigner_jar="${DX_APKSIGNER_JAR:?inspect_apk: DX_APKSIGNER_JAR names apksigner.jar}"
java="${DX_JAVA:?inspect_apk: DX_JAVA names the java binary}"
dexdump="${DX_DEXDUMP:?inspect_apk: DX_DEXDUMP names the dexdump binary}"
badging="$("${aapt}" dump badging "${apk}")"
for want in "package: name='${app_id}'" "sdkVersion:'${min_sdk}'" "application-label:'${label}'" "launchable-activity: name='${activity}'" "uses-permission: name='android.permission.VIBRATE'"; do
	echo "${badging}" | grep -qF "${want}" || {
		echo "badging misses ${want}"
		exit 1
	}
done
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
unzip -p "${apk}" classes.dex >"${work}/classes.dex"
classes="$("${dexdump}" "${work}/classes.dex")"
for class in NativeBridge Report MainActivity; do
	echo "${classes}" | grep -qF "Lorg/example/adoptandroid/${class};" || {
		echo "dex misses ${class}"
		exit 1
	}
done
unzip -p "${apk}" assets/greeting.txt >"${work}/greeting.txt"
cmp "${work}/greeting.txt" "${asset}" || {
	echo "packaged asset differs from ${asset}"
	exit 1
}
old_ifs="${IFS}"
IFS=","
for abi in ${abis}; do
	IFS="${old_ifs}"
	unzip -oq "${apk}" "lib/${abi}/lib${lib}.so" -d "${work}"
	"${readelf}" --dyn-syms "${work}/lib/${abi}/lib${lib}.so" | grep -q " ${symbol}$" || {
		echo "lib/${abi}/lib${lib}.so misses ${symbol}"
		exit 1
	}
done
"${java}" -jar "${apksigner_jar}" verify "${apk}" || {
	echo "apksigner rejects ${apk}"
	exit 1
}
echo "inspect_apk: ${apk} installs ${app_id} with lib${lib}.so for ${abis}"
