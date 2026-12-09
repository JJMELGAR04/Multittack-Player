# LIVEPLAYER — Estado del desarrollo

| | |
|---|---|
| **Fase actual** | **FASE 8 — SEPARADOR DE PISTAS («Separar canción»)** |
| **Estado** | Implementada y probada en este equipo. ⏳ **Esperando la aprobación del usuario** para fusionarla en `main` |
| **Rama** | `feature/phase-8-stem-separator` |
| **Versión** | 1.0.1 (se sube al aprobar) |
| **Fecha** | 2026-12-09 |
| **Fases anteriores** | Fases 1 a 7 ✅ (informes en [`docs/fases/`](docs/fases/)) |

**Informe completo, con mediciones de calidad y tiempo:** [`docs/fases/FASE-8.md`](docs/fases/FASE-8.md)

## En resumen
- **Songs › Separar canción**: un MP3 o WAV se convierte en **Click + Batería, Bajo, Voz, Guitarra, Piano y Otros**. Es gratis, funciona sin internet y todo se hace en esta computadora (Demucs v4 de Meta en ONNX Runtime de Microsoft, los dos con licencia MIT).
- **Prioridad del usuario, la batería limpia**: con el método «batería primero», la mezcla sin batería queda **3,4 dB más limpia** que con la separación directa, y las otras pistas suman exactamente la canción menos la batería.
- **Click en todas las canciones**: tempo y primer tiempo del compás detectados con batería + bajo. Se comprobó con un click original (*Ancient*, 96 BPM) y con *Misery Business* (173 BPM).
- **Misery Business (3:19) se separa en 5 min 30 s** en la laptop del usuario, usando la mitad del procesador.
- Pruebas: typecheck ✅ · Vitest 51/51 ✅ · Rust ✅ · separación de punta a punta con modelos reales ✅ · **E2E 129/129** ✅

## Pendiente
1. **Escuchar** `MUSICA/Separado con la app - Misery Business/` (sobre todo *Prueba - sin bateria con click.wav*) y aprobar la fase.
2. **Decisión del usuario:** ¿publicar los dos modelos (290 MB) en GitHub Releases (`stem-models-v1`)? Así, quien compile desde el repositorio los descarga solo, sin instalar Python.
3. Sigue pendiente desde la fase 7: la prueba de instalación desde cero junto con el usuario y la versión de Mac.
