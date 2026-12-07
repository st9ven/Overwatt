<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo.svg" alt="overwatt" width="360">
  </picture>
</p>

<p align="center">
  <b>Descubre cuánta energía gasta tu GPU en frames que nunca llegas a ver.</b><br>
  Mide tu tarjeta gráfica mientras juegas y te dice cuántos vatios podrías ahorrar sin perder fluidez.<br>
  Solo lectura, sin conexión y seguro por diseño.
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

<p align="center">
  <img src="assets/demo.gif" alt="Overwatt grabando una sesión en la terminal y abriendo después su informe HTML" width="860">
  <br>
  <sub>Sesión simulada de una RTX 3060 Ti (<code>--demo</code>): el 35% de la energía mientras se jugaba se fue en frames por encima del objetivo.</sub>
</p>

---

Tu GPU funciona a máxima potencia aunque el juego ya vaya muy por encima de la frecuencia de tu monitor. Una tarjeta dando 140 FPS en una pantalla de 60 Hz puede gastar **entre 60 y 70 W más de lo necesario**: más calor, más ruido y una factura de luz más alta, por frames que tu pantalla nunca muestra.

**Overwatt mide ese desperdicio.** Déjalo funcionando mientras juegas. Registra consumo, FPS, relojes y temperatura, y te dice cuántos vatios ahorrarías con un límite de potencia más bajo manteniendo tus FPS objetivo. Nunca cambia nada en tu PC.

```powershell
.\overwatt.exe observe --target-fps 60
```

## Qué detecta

| | Hallazgo | Qué significa |
|---|---|---|
| ⚡ | **Potencia de sobra** | Tu GPU da más FPS que tu objetivo. Overwatt estima los vatios que ahorraría un límite de potencia con la misma fluidez. |
| 💤 | **Consumo alto en reposo** | La tarjeta gasta más de 40 W en el escritorio en lugar de 15 a 25 W. Suele deberse a varios monitores, al modo "máximo rendimiento" del driver o a una app que mantiene la GPU despierta. |
| 🌡️ | **Temperatura** | La GPU llega a 83 °C o más. Conviene revisar la ventilación y el polvo. |
| 🧠 | **VRAM al límite** | La memoria de vídeo pasa del 90%, una causa habitual de tirones. |

Cada sesión termina con un resumen en la terminal y un **informe HTML** completo: gráficas interactivas, modo claro y oscuro y los datos en bruto, en un solo archivo que funciona sin internet.

## Seguro por diseño

> [!IMPORTANT]
> Overwatt 0.1 **solo lee**. No cambia ningún ajuste de tu PC.

La versión 0.1 es estrictamente de **solo lectura**, y eso se comprueba automáticamente en cada commit:

- Nunca cambia límites de potencia, relojes, voltaje, ventiladores, drivers, el registro ni la BIOS.
- Nunca inyecta nada en los juegos: los FPS se leen del sistema de eventos de Windows, así que es compatible con los antitrampas.
- Nunca se conecta a internet.

Más detalles en [SAFETY.md](SAFETY.md).

## Cómo empezar

Necesitas Windows y una GPU NVIDIA.

1. Descarga `overwatt-vX.Y.Z-windows-x64.zip` de [Releases](https://github.com/st9ven/Overwatt/releases/latest) y descomprímelo. Incluye [PresentMon](https://github.com/GameTechDev/PresentMon) para medir los FPS.
2. En esa carpeta, haz clic derecho en un espacio vacío y elige **Abrir en Terminal**. Ábrela **como administrador** para medir FPS.
3. Inicia una sesión, juega un rato y pulsa **Ctrl+C**:

```powershell
.\overwatt.exe info                       # tu GPU y sus límites de potencia
.\overwatt.exe observe --target-fps 60    # grabar una sesión
```

4. Genera el informe con el paquete de Python de la misma release:

```powershell
pip install overwatt_report-0.1.0-py3-none-any.whl
overwatt-report sessions --open
```

**¿No tienes una GPU NVIDIA?** Prueba todo con datos simulados: `overwatt observe --demo`.

## Más información

La documentación completa (comparativa, preguntas frecuentes, hoja de ruta y cómo contribuir) está en el [README en inglés](README.md).

## Licencia

MIT. Hecho con [Claude Code](https://claude.com/claude-code). PresentMon es © Intel Corporation, con licencia MIT; su licencia se incluye en cada release.
