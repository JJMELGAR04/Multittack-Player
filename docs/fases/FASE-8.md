# LIVEPLAYER — Informe de la fase 8

| | |
|---|---|
| **Fase actual** | **FASE 8 — SEPARADOR DE PISTAS («Separar canción»)** |
| **Estado** | ✅ **Aprobada por el usuario** (2026-12-09) y fusionada en `main` · versión 1.1.0 |
| **Rama** | `feature/phase-8-stem-separator` |
| **Fecha** | 2026-12-09 |
| **Fases anteriores** | Fases 1 a 7 ✅ |

## Objetivo (acordado con el usuario)
Si solo se tiene el MP3 o WAV de una canción (por ejemplo, de una banda como Paramore), LIVEPLAYER la separa en pistas **gratis y en la propia computadora**. Lo que pidió el usuario:

- **Click en todas las canciones**.
- **Batería lo más limpia posible**. Es lo más importante: se quiere silenciar la batería y que no se escuche en las demás pistas.
- **Guitarra y piano lo más limpios posible**.

## Cómo funciona
1. **Songs › Separar canción**: se elige el archivo (MP3, WAV, FLAC, AIFF u OGG) y el compás.
2. El motor de la app decodifica el audio, con el mismo decodificador y la misma compensación de retardo de MP3 que al cargar canciones.
3. **Método «batería primero»** (el que ganó en las mediciones):
   1. el modelo **especialista en batería** (`htdemucs_ft`, batería) saca la batería de la canción completa;
   2. el modelo de **6 fuentes** (`htdemucs_6s`) separa el resto, ya sin batería, en voz, bajo, guitarra, piano y otros;
   3. si todavía encuentra algo de batería en el resto, lo devuelve a la pista de batería. El sobrante del modelo va a «Otros». Así las pistas que no son batería suman **exactamente** la canción menos la batería.
4. **Click**: se detecta el tempo y el primer tiempo de cada compás a partir de **batería + bajo**. Si no se encuentra, se usa la mezcla completa. Luego se genera un click con acento en el primer tiempo y un sonido suave, sin chasquidos.
5. Se abre la **misma ventana de revisión que al importar**, con las 7 pistas ya identificadas. El click sale solo por los in-ears. Se escucha cada pista y se pulsa **Guardar canción**.

Todo corre en segundo plano y usa la mitad del procesador; la otra mitad queda para el audio. Hay barra de progreso, tiempo restante, cancelación y aviso en Songs si se cierra la ventana.

## Funcionalidades

Leyenda: ✅ Implementado y probado · ⏳ Pendiente

| Funcionalidad | Estado | Evidencia |
|---|---|---|
| Botón **Separar canción** en Songs, ventana con archivo y compás, progreso, tiempo restante, cancelar y «seguir en segundo plano» | ✅ | Vitest + E2E |
| Separación «batería primero» con Demucs v4 en **ONNX Runtime**, dentro de la app (sin Python) | ✅ | Prueba de Rust con los modelos reales + E2E |
| STFT/iSTFT en Rust **idénticas a PyTorch** | ✅ | Pruebas contra datos de referencia de PyTorch (diferencia < 0,0001) |
| Calidad **igual a la de PyTorch** | ✅ | Mismas cifras en *Ancient* (ver abajo) |
| **Click** con acento en el compás, detectado de batería + bajo | ✅ | *Ancient*: 96 BPM y primer tiempo del compás correcto (comparado con su click original). *Misery Business*: 173 BPM |
| Las 7 pistas entran **ya identificadas** a la revisión de importación (click → in-ears) | ✅ | E2E |
| **Separar otra vez el mismo archivo abre la canción guardada**, sin esperar de nuevo | ✅ | E2E |
| Borrar la canción borra las pistas creadas, pero nunca el archivo original | ✅ | E2E |
| Pistas en WAV de 24 bits; en 32 bits flotante si alguna pasa de 0 dBFS, para no recortar nunca | ✅ | Prueba de Rust |
| El separador se incluye en el instalador. Si faltan los modelos, la app funciona igual y el botón queda desactivado con una explicación | ✅ | |
| `node tools/fetch-stem-separator.mjs` y `tools/stems/export_models.py` para preparar el separador desde el repositorio | ✅ | Exportador probado; ONNX vs PyTorch: diferencia 3·10⁻⁵ |
| Licencias: Demucs (MIT, Meta), ONNX Runtime (MIT, Microsoft) y runtime de C++ en *Acerca de* y en `THIRD_PARTY_NOTICES.md` | ✅ | Prueba de Rust + E2E |
| Descarga de los modelos desde GitHub Releases (`stem-models-v1`) para quien compile desde el repositorio | ✅ | Publicados con aprobación del usuario (2026-12-09); descargados de nuevo y comprobados por SHA-256 |

## Mediciones (laptop i5-7200U, 2 núcleos, solo procesador)

**Calidad en *Ancient*.** Es una canción real que trae sus pistas originales. Se mezclaron las pistas, se separó la mezcla y se comparó con las originales. En SDR, más alto es mejor; en «batería que queda», más negativo es mejor.

| Método | Batería | **Mezcla sin batería** | Batería que queda en las otras pistas | Bajo | Guitarra | Piano |
|---|---|---|---|---|---|---|
| Separación directa en 6 pistas | 10,6 dB | 13,4 dB | −18,1 dB | 12,6 dB | 6,9 dB | 2,3 dB |
| **Batería primero (el elegido)** | **10,9 dB** | **16,8 dB** | −18,0 dB | 12,6 dB | 7,0 dB | 2,2 dB |
| Batería primero + filtro Wiener extra (probado y **descartado**: empeora) | 7,1–8,0 dB | 13,0–13,9 dB | −13 a −15 dB | ~9 dB | 6,3 dB | 1,9 dB |
| **Versión final en la app (Rust/ONNX)** | **10,9 dB** | **16,8 dB** | −18,0 dB | 12,6 dB | 7,0 dB | 2,2 dB |

En la canción de prueba sintética, la pista de batería se queda con **el 100 % de la batería**, y en las demás no queda nada medible.

**Tiempo.**

| Canción | PyTorch (prueba de concepto) | **App (ONNX Runtime, 2 hilos)** |
|---|---|---|
| *Misery Business* (3:19) | 12 min 25 s | **5 min 30 s** |
| *Ancient* (4:10) | 14 min 50 s | ~7 min |

Con 2 hilos, el separador es solo un 7 % más lento que con 4, y deja libre la mitad del procesador.

## Pruebas realizadas (2026-12-09)

| Suite | Resultado |
|---|---|
| Typecheck | ✅ 0 errores |
| UI (Vitest) | ✅ 51/51 (nuevas: ventana del separador y textos de tiempo restante) |
| Rust (`liveplayer-db` 15, `liveplayer-engine` 4, `liveplayer-desktop` 8, `liveplayer-stems` 6) | ✅ (nuevas: decodificar desde otro hilo, tempo de un click, STFT = PyTorch, click sin chasquidos, WAV) |
| Separación de punta a punta con los modelos reales (`cargo test -p liveplayer-stems --release -- --ignored`) | ✅ Batería al 100 % en su pista; las pistas suman la mezcla (error < 0,001) |
| Motor C++ (ABI v9: decodificar y analizar tempo sin instancia del motor) | ✅ 4/4 suites, incluida la de resistencia |
| E2E sobre la app real | ✅ **129/129** (nuevas: separar, 7 pistas identificadas, 96 BPM, guardar, abrir otra vez, borrar) |

## Limitaciones conocidas
- **Las dos guitarras quedan en una sola pista**, y los **coros van con la voz**. Así lo hacen los modelos gratuitos actuales.
- **El piano es la pista más débil** (2,2 dB en *Ancient*). En canciones sin piano esa pista queda casi vacía.
- **Queda un poco de batería** en las otras pistas (−18 dB): suena muy bajito, sobre todo platillos. Con la banda en vivo casi no se nota.
- **Tiempo**: en una laptop de 2 núcleos, aproximadamente 1,6 veces lo que dura la canción. Mientras se separa no hay que usar esa computadora para tocar en vivo.
- **El click asume un tempo fijo**: sirve para canciones grabadas con click, que es lo normal en estudio. En canciones con tempo libre, el click se puede desfasar.
- **El instalador pasa de 212 MB a 418 MB** por los modelos.
- La versión de Mac del separador no se ha compilado. La herramienta ya descarga ONNX Runtime para Mac, pero falta probarla.
