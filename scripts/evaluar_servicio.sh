#!/usr/bin/env bash
# Fase 1 de la hoja de ruta V2: evalúa una malla descargada de un servicio de imagen a 3D.
#
#   scripts/evaluar_servicio.sh SERVICIO MALLA.glb [NOMBRE]
#
# Deja en assets/resultados/servicios/SERVICIO/NOMBRE/:
#   info.txt          triángulos, texturas, partes, esqueleto y tamaño (`anime2waifu3d info`)
#   fila.md           la fila para la tabla de docs/investigacion.md
#   preparado.glb     el personaje tras `preparar` (capas, rig, pelo, falda y cara)
#   preparar.log      lo que contó `preparar` y cuánto tardó
#   original.png      la malla tal cual, de frente y de lado
#   montaje.png       el personaje preparado: capas, poses y expresiones
set -euo pipefail

if [[ $# -lt 2 ]]; then
    echo "uso: $0 SERVICIO MALLA.glb [NOMBRE]" >&2
    exit 2
fi
servicio=$1
malla=$(realpath "$2")
nombre=${3:-$(basename "${malla%.*}")}
raiz=$(cd "$(dirname "$0")/.." && pwd)
app="$raiz/target/release/anime2waifu3d"
salida="$raiz/assets/resultados/servicios/$servicio/$nombre"
mkdir -p "$salida"
[[ -x "$app" ]] || (cd "$raiz" && cargo build --release)

echo "== $servicio / $nombre"
"$app" info "$malla" | tee "$salida/info.txt"
"$app" info "$malla" --tabla > "$salida/fila.md"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
foto() { "$app" "$1" --shot "$tmp/$2.png" --size 300x600 --no-grid "${@:3}"; }

foto "$malla" o_frente
foto "$malla" o_lado --yaw 90
magick montage "$tmp"/o_frente.png "$tmp"/o_lado.png -tile 2x1 -geometry +4+4 "$salida/original.png"

inicio=$(date +%s)
"$app" preparar "$malla" "$salida/preparado.glb" 2>&1 | tee "$salida/preparar.log"
echo "tiempo de preparar: $(( $(date +%s) - inicio )) s" | tee -a "$salida/preparar.log"

p="$salida/preparado.glb"
foto "$p" 1_capas --mode layers
foto "$p" 2_textura
foto "$p" 3_espalda --yaw 180
foto "$p" 4_saludo --pose saludo
foto "$p" 5_jarras --pose jarras
foto "$p" 6_feliz --expression feliz --camera 3
magick montage "$tmp"/[1-6]_*.png -tile 6x1 -geometry +4+4 "$salida/montaje.png"
echo "-> $salida"
