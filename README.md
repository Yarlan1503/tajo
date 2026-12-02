<p align="center"><img src="assets/tajo.svg" width="88" height="88" alt="Icono de Tajo: un pétalo de cempasúchil entre dos marcas de corte"></p>
<h1 align="center">Tajo</h1>
<p align="center"><strong>Quédate con el fragmento, conserva el original.</strong><br>Recortador de video de escritorio para Fedora y Windows.</p>

A veces solo quieres guardar una jugada, una frase o los últimos segundos de una grabación. Con Tajo abres el video, marcas dónde empieza y dónde termina el fragmento, y lo guardas como MP4. No hay que crear un proyecto ni subir el video a ningún sitio.

![Tajo en Fedora: un lago al atardecer y, debajo, seis segundos de video seleccionados en naranja cempasúchil.](assets/tajo-en-fedora.png)

*En la captura, el corte va de 2,500 a 8,500 segundos. El cabezal lila indica el fotograma que estás viendo; la franja naranja cempasúchil, lo que vas a guardar. La paleta se llama «Camino de cempasúchil» y solo se aplica a la interfaz: el video conserva sus colores.*

Los fotogramas bordados aparecen solo antes de abrir un video. La ilustración y el pétalo que acompaña al MP4 recién guardado aparecen con un fundido breve, sin bucles. En GNOME y Windows se muestra todo de inmediato si desactivaste las animaciones del sistema antes de abrir Tajo.

## Tu primer corte

1. **Abre un video.** Arrástralo a la ventana o pulsa **Abrir video** (`Ctrl` + `O`).
2. **Arrastra los extremos naranjas** para elegir qué conservar. La imagen cambia mientras los mueves. Para explorar sin modificar el corte, mueve el cabezal lila. También puedes pulsar **Marcar inicio** o **Marcar final** en la posición del cabezal, o escribir un tiempo como `01:12.500`.
3. **Comprueba el corte con un clic.** Pulsa el segundo botón, **Reproducir el corte**: arranca en Inicio y se detiene en Final. Puedes bajar la velocidad hasta **0,5×** para afinar un corte o subirla hasta **2×** para revisar un tramo largo.
4. Pulsa **Guardar fragmento** y dale un nombre al MP4. Al terminar, puedes pulsar **Ver video** para reproducirlo o **Abrir carpeta** para encontrarlo. Tajo no modifica el original ni sobrescribe un archivo que ya exista.

### Para afinar sin pelearte con el ratón

| Si quieres… | Haz esto |
| :--- | :--- |
| Mover el cursor mientras miras la imagen | Arrastra sobre la línea de tiempo o usa `←` y `→` fuera de un campo de texto. |
| Ajustar Inicio o Final sin volver a escribirlo | Con el campo seleccionado, pulsa `↑` o `↓`. También puedes mantener presionadas las flechas junto al valor. |
| Cambiar el tamaño del paso | Las flechas avanzan **100 ms** por paso. Con `Mayús`, **1 s**; con `Ctrl`, **1 ms**. |
| Examinar un tramo de un video largo | Acerca la línea con **Zoom +**. Arrastra la barra inferior para recorrerla sin mover el cursor ni cambiar el corte. |

**Qué se exporta:** video H.264 en un contenedor MP4, con la primera pista de audio en AAC si la hay. No incluye subtítulos ni pistas secundarias. Los tiempos se pueden escribir en milisegundos; el corte se ajusta a los fotogramas disponibles, no solo a los fotogramas clave.

## Ejecutar o compilar

Este repositorio contiene el **código fuente de Tajo 0.5.1**. Esta versión reduce el trabajo de FFmpeg al buscar un solo fotograma, sin cambiar cómo se reproduce o exporta un corte. Si ya tienes una copia compilada, no necesitas instalar Rust. En ambas plataformas hace falta un controlador gráfico compatible con OpenGL.

| Plataforma | Si ya tienes el paquete |
| :--- | :--- |
| **Windows 10/11 · x64** | Abre `Tajo-0.5.1-Windows-x64.exe` con doble clic. Incluye FFmpeg y ffprobe: no requiere instalador, internet ni permisos de administrador. |
| **Fedora · x86_64** | Extrae el `.tar.gz` y ejecuta `./tajo`. La app usa FFmpeg y ffprobe del sistema, un codificador H.264 de software, Zenity para los diálogos y ALSA para el audio. |

<details>
<summary><strong>Compilar y probar en Fedora</strong></summary>

Con Git, Rust estable reciente, Cargo y un compilador de C instalados, añade las dependencias que te falten. Si ya usas FFmpeg de RPM Fusion, consérvalo en vez de instalar `ffmpeg-free`.

```sh
sudo dnf install ffmpeg-free openh264 zenity alsa-lib-devel pkgconf-pkg-config

git clone https://github.com/Yarlan1503/tajo.git
cd tajo
cargo build --release --locked
./target/release/tajo
```

Para correr todas las pruebas, incluidas las que reproducen y exportan un video con FFmpeg:

```sh
cargo test --locked -- --include-ignored
```

</details>

<details>
<summary><strong>Compilar el ejecutable portátil de Windows desde Fedora</strong></summary>

La compilación ordinaria usa un `ffmpeg` y un `ffprobe` externos. Para producir **un solo `.exe`** necesitas Rust, llvm-mingw UCRT en `PATH`, GNU make, NASM, Python 3 y pkg-config. Descarga y extrae [FFmpeg 9.1](https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz) y [OpenH264 2.7.0](https://github.com/cisco/openh264/tree/v2.7.0). Sustituye las rutas del ejemplo por las tuyas y ejecuta desde la raíz del repositorio:

```sh
rustup target add x86_64-pc-windows-gnullvm
bash scripts/build-windows-media.sh /ruta/ffmpeg-9.1 /ruta/openh264-2.7.0 /ruta/trabajo
python3 scripts/stage-windows-media.py /ruta/trabajo/runtime /ruta/carga
TAJO_MEDIA_DIR=/ruta/carga \
CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_LINKER=x86_64-w64-mingw32-clang \
  cargo build --release --locked --target x86_64-pc-windows-gnullvm --features portable-windows
```

El ejecutable queda en `target/x86_64-pc-windows-gnullvm/release/tajo.exe`. Las pruebas bajo Wine no sustituyen una comprobación en Windows nativo.

</details>

Tajo está escrito en **Rust**. La interfaz usa [egui/eframe](https://github.com/emilk/egui), el audio usa [Rodio](https://github.com/RustAudio/rodio) y el procesamiento de video corre en [FFmpeg](https://ffmpeg.org/). El paquete portátil usa FFmpeg bajo LGPL 2.1 o posterior y OpenH264 bajo BSD de dos cláusulas. El script [`release-windows-portable.py`](scripts/release-windows-portable.py) prepara las fuentes y los avisos de terceros en un ZIP separado del ejecutable.
