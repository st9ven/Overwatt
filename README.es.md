<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo.svg" alt="overwatt" width="380">
  </picture>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

<h3 align="center">Descubre cuánta energía gasta tu GPU en frames que nunca llegas a ver.</h3>

<p align="center">
  Overwatt mide tu GPU NVIDIA mientras juegas, te muestra cuánta energía se va en frames por encima de tu objetivo<br>
  y puede recortarla automáticamente con el modo eco. App de escritorio y CLI, núcleo en Rust, seguridad auditada.
</p>

<p align="center">
  <img src="assets/app-demo.gif" alt="La app de Overwatt: eliges tus FPS objetivo, grabas una sesión y ves los resultados" width="860">
  <br>
  <sub>La app con su demo integrada (datos simulados de una RTX 3060 Ti).</sub>
</p>

---

## Instalación

**App de escritorio (recomendada).** Descarga `Overwatt-X.Y.Z-Setup.exe` de la [última release](https://github.com/st9ven/Overwatt/releases/latest), instálala y abre Overwatt desde el menú Inicio. PresentMon viene incluido; no hace falta instalar nada más.

**Línea de comandos.** Descarga `overwatt-cli-vX.Y.Z-windows-x64.zip` de la misma release, o compílalo desde el código (ver el [README en inglés](README.md#build-from-source)).

> [!NOTE]
> Necesitas Windows 10/11 y una GPU NVIDIA. Overwatt pide permisos de administrador al abrirse porque Windows solo entrega los eventos de frames de cada juego a procesos elevados. Mientras las releases no estén firmadas digitalmente, SmartScreen puede mostrar *"Windows protegió tu PC"*: pulsa **Más información → Ejecutar de todas formas**. Si quieres, comprueba la descarga con `SHA256SUMS.txt`.

## Cómo se usa

1. Abre Overwatt y elige tus FPS objetivo (normalmente la frecuencia de tu monitor).
2. Pulsa **Start session**, abre tu juego y juega de 5 a 10 minutos.
3. Vuelve a Overwatt y pulsa **Stop & analyse**: verás cuántos vatios podrías ahorrar, gráficas de la sesión y avisos como un consumo alto en reposo.

**Modo eco (opcional).** Actívalo antes de empezar: mientras el juego vaya muy por encima de tu objetivo, Overwatt baja el límite de potencia de la tarjeta; si los FPS bajan, devuelve toda la potencia al instante. Al terminar, o si algo falla, el límite original vuelve. <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> (o <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F12</kbd>) lo desactiva desde dentro de cualquier juego.

Al iniciar una sesión eliges el modo: **Measure only** (solo mide, por defecto), **Eco** (ahorra energía bajando el límite de potencia mientras el juego va muy por encima de tu objetivo) o **Performance** (beta: da a la tarjeta la máxima potencia que permite su driver mientras juegas, y vuelve a lo normal a 80 °C). Los dos últimos son opcionales, solo duran la sesión y se restauran aunque el PC se cuelgue. Además, cada sesión revisa qué limita tus FPS (el procesador, el límite de potencia, el calor o el enlace PCIe), sin cambiar nada.

Cada sesión muestra también el 1% low y los tirones (stutters) por minuto, para comprobar que ahorrar no te quitó fluidez. En **History** puedes marcar dos sesiones y compararlas lado a lado, por ejemplo el mismo juego con y sin modo eco.

Las sesiones se guardan solo en tu PC (**History → Open folder** te lleva a ellas), y con **Save & share report** obtienes un informe HTML para compartir.

## Seguridad

> [!IMPORTANT]
> Medir solo lee. El modo eco, si lo activas, cambia un único ajuste: el límite de potencia, nunca por encima del que tenías, y se restaura al terminar, al cerrar Overwatt, si falla y al reiniciar. Nunca toca relojes, voltaje, ventiladores, drivers, el registro ni la BIOS, y no se conecta a internet.

Una auditoría automática revisa el código en cada commit: falla si cualquier parte que no sea el módulo de control cambia algo en la GPU, o si desaparece alguna de las protecciones de restauración. Los FPS se leen del sistema de eventos de Windows, sin inyectar nada en los juegos. Más detalles en [SAFETY.md](SAFETY.md).

## Más información

La documentación técnica completa (arquitectura, CLI, modelo de ahorro, cómo compilar y cómo contribuir) está en el [README en inglés](README.md).

## Licencia y créditos

Overwatt se ofrece "tal cual", sin garantía de ningún tipo. NVIDIA, GeForce y RTX son marcas de NVIDIA Corporation; Intel es una marca de Intel Corporation. Overwatt es un proyecto independiente, sin relación con ninguna de las dos.

Overwatt usa la [licencia MIT](LICENSE). Copyright (c) 2026 st9ven y los colaboradores de Overwatt.

Las releases incluyen [PresentMon](https://github.com/GameTechDev/PresentMon) de Intel, bajo su licencia MIT, que se distribuye junto a él. Los componentes de terceros y sus licencias están en [ATTRIBUTION.md](ATTRIBUTION.md).

<p align="center">
  <br>
  <img src="assets/app-icon.svg" alt="" width="36">
  <br>
  <sub>Hecho por <a href="https://github.com/st9ven">st9ven</a> y colaboradores.</sub>
</p>
