<div align="center">

# Overwatt

**Descubre cuánta energía gasta tu GPU en frames que nunca llegas a ver.**

[English](README.md) · [Seguridad](SAFETY.md) · [Arquitectura](docs/architecture.md)

<img src="docs/img/report-light.png" width="720" alt="Informe de Overwatt con un ahorro posible del 35%">

</div>

---

La mayoría de las GPUs funcionan a máxima potencia aunque el juego ya vaya muy
por encima de la frecuencia del monitor. Una 3060 Ti dando 140 FPS en una
pantalla de 60 Hz puede gastar **60-70 W más de lo necesario**, con más calor,
más ruido y una factura de luz más alta.

Overwatt lo mide. Mientras juegas registra consumo, FPS, relojes y temperatura,
y luego te dice cuántos vatios podrías ahorrar **sin perder ningún frame visible**.

## Características

- **Medidas reales**: consumo, uso, relojes, temperatura y VRAM desde el driver
  de NVIDIA (NVML), y FPS de cada juego con Intel PresentMon.
- **Estimación de ahorro**: un modelo conservador del límite de potencia más bajo
  que mantiene tus FPS objetivo, siempre dentro de los límites reales de tu tarjeta.
- **Diagnóstico**: detecta consumo alto en reposo (un desperdicio muy común e
  invisible), sobrecalentamiento y VRAM al límite, con las causas probables.
- **Informe offline**: un solo archivo HTML con gráficas interactivas, modo claro
  y oscuro y los datos en bruto. Sin internet y sin rastreo.
- **Seguro por diseño**: la versión 0.1 es solo de lectura y la CI lo comprueba
  en cada cambio. Consulta [SAFETY.md](SAFETY.md).
- **Compatible con antitrampas**: no inyecta nada en los juegos.

## Inicio rápido

1. Descarga `overwatt-vX.Y.Z-windows-x64.zip` de
   [Releases](https://github.com/st9ven/Overwatt/releases) y descomprímelo.
2. *(Opcional, para medir FPS)* Descarga la versión de consola de
   [PresentMon](https://github.com/GameTechDev/PresentMon/releases)
   (`PresentMon-2.x.x-x64.exe`) en la misma carpeta.
3. Abre una terminal **como administrador** en esa carpeta y ejecuta:

```powershell
.\overwatt.exe info                       # tu GPU y sus límites de potencia
.\overwatt.exe observe --target-fps 60    # juega un rato y pulsa Ctrl+C
```

4. Genera el informe:

```powershell
pip install overwatt_report-0.1.0-py3-none-any.whl   # de la misma release
overwatt-report sessions --open
```

¿No tienes una GPU NVIDIA? Prueba todo con datos simulados:

```bash
overwatt observe --demo && overwatt-report sessions --open
```

## Cómo funciona

Un agente pequeño en Rust lee la GPU dos veces por segundo y guarda archivos
JSON. Un paquete de Python sin dependencias los convierte en el informe. La
fórmula de ahorro y el formato de los archivos están en
[docs/architecture.md](docs/architecture.md).

## Hoja de ruta

- [x] **v0.1 Observación**: medir, estimar e informar (solo lectura)
- [ ] **v0.2 Modo adaptativo**: bajar el límite de potencia automáticamente para
      mantener los FPS objetivo, con las reglas de [SAFETY.md](SAFETY.md)
- [ ] **Asesor híbrido**: sugerir mover apps ligeras (navegador, Discord) a la
      gráfica integrada del procesador para liberar la tarjeta dedicada
- [ ] Perfiles por juego que se aprenden con el uso
- [ ] Soporte para AMD (ADLX) y Linux
- [ ] Tabla comunitaria de eficiencia (FPS por vatio según GPU y juego)

## Contribuir

Lo más valioso son los resultados de GPUs reales: graba una sesión y abre un
issue de tipo *Share a result*. Para código, consulta [CONTRIBUTING.md](CONTRIBUTING.md).

## Créditos

Creado y mantenido por **[st9ven](https://github.com/st9ven)**, con Claude (Anthropic) como colaborador.

## Licencia

[MIT](LICENSE) © st9ven. PresentMon es un proyecto independiente de Intel con su propia
licencia y no se incluye en este repositorio.
