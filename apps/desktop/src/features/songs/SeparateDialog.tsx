import { useState } from "react";
import { AudioLines, FileAudio, X } from "lucide-react";
import type { StemStatus, TimeSignature } from "@/lib/ipc/types";
import { TIME_SIGNATURES } from "@/features/studio/model";

const AUDIO_EXTENSIONS = ["mp3", "wav", "wave", "flac", "aif", "aiff", "ogg"];

/** Native picker for one finished song. */
export async function pickSongToSeparate(): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({
    multiple: false,
    title: "Elige la canción que quieres separar",
    filters: [{ name: "Audio", extensions: AUDIO_EXTENSIONS }],
  });
  return typeof picked === "string" ? picked : null;
}

export const STAGE_LABEL: Record<StemStatus["stage"], string> = {
  "": "Preparando…",
  decode: "Leyendo el archivo",
  drums: "Separando la batería",
  instruments: "Separando voz, bajo, guitarra y piano",
  click: "Detectando el tempo y creando el click",
  write: "Guardando las pistas",
  done: "Listo",
};

export function formatEta(sec: number | null): string {
  if (sec == null) return "calculando el tiempo restante…";
  if (sec < 60) return "falta menos de un minuto";
  const min = Math.round(sec / 60);
  return min === 1 ? "falta 1 minuto aprox." : `faltan ${min} minutos aprox.`;
}

interface Props {
  status: StemStatus | null;
  onStart: (path: string, timeSignature: TimeSignature) => Promise<void>;
  onCancelJob: () => void;
  onClose: () => void;
}

export function SeparateDialog({ status, onStart, onCancelJob, onClose }: Props) {
  const [path, setPath] = useState<string | null>(null);
  const [meter, setMeter] = useState<TimeSignature>("4/4");
  const [starting, setStarting] = useState(false);
  const [pickError, setPickError] = useState<string | null>(null);
  const running = !!status?.running;
  const available = status?.available ?? false;
  const fileName = path?.split(/[\\/]/).pop() ?? null;

  const choose = async () => {
    try {
      setPickError(null);
      const p = await pickSongToSeparate();
      if (p) setPath(p);
    } catch (e) {
      setPickError(e instanceof Error ? e.message : String(e));
    }
  };

  const start = async () => {
    if (!path || starting) return;
    setStarting(true);
    try {
      await onStart(path, meter);
    } finally {
      setStarting(false);
    }
  };

  const field = "rounded-md border border-ink-700 bg-ink-950 px-2.5 py-1.5 text-sm text-ink-100 focus:border-info-500 focus:outline-none";
  const pct = Math.round((status?.progress ?? 0) * 100);

  return (
    <div className="fixed inset-0 z-40 flex items-center justify-center bg-black/70 p-6" role="dialog" aria-modal aria-label="Separar canción">
      <div className="w-full max-w-xl overflow-hidden rounded-2xl border border-ink-700 bg-ink-900 shadow-2xl">
        <header className="flex items-center gap-3 border-b border-ink-800 px-6 py-4">
          <AudioLines className="text-info-400" size={22} />
          <h2 className="flex-1 text-lg font-bold">Separar canción</h2>
          <button type="button" onClick={onClose} aria-label={running ? "Ocultar" : "Cerrar"} className="text-ink-400 hover:text-ink-100">
            <X size={20} />
          </button>
        </header>

        {running ? (
          <div className="space-y-4 px-6 py-5" data-stems-running>
            <p className="truncate text-sm font-semibold text-ink-100" title={status?.sourceName}>
              {status?.sourceName}
            </p>
            <div>
              <div className="mb-1.5 flex items-baseline justify-between text-xs text-ink-300">
                <span>{STAGE_LABEL[status?.stage ?? ""]}</span>
                <span className="font-mono text-ink-100">{pct} %</span>
              </div>
              <div className="h-2.5 overflow-hidden rounded-full bg-ink-800" role="progressbar" aria-valuenow={pct} aria-valuemin={0} aria-valuemax={100}>
                <div className="h-full rounded-full bg-info-500 transition-[width] duration-500" style={{ width: `${pct}%` }} />
              </div>
              <p className="mt-1.5 text-xs text-ink-400">{formatEta(status?.etaSec ?? null)}</p>
            </div>
            <p className="rounded-lg border border-live-500/40 bg-live-500/10 px-3 py-2 text-xs text-live-400">
              Mientras se separa, la computadora trabaja al máximo. Puedes cerrar esta ventana y seguir usando LIVEPLAYER, pero no la uses para tocar en vivo
              hasta que termine.
            </p>
          </div>
        ) : (
          <div className="space-y-4 px-6 py-5">
            <p className="text-sm text-ink-300">
              Elige una canción completa (MP3, WAV, FLAC…). LIVEPLAYER la separa en <b className="text-ink-100">Batería, Bajo, Voz, Guitarra, Piano y Otros</b>, y crea
              una pista de <b className="text-ink-100">Click</b> al tempo de la canción. Todo se hace en esta computadora, sin internet.
            </p>
            {!available && status && (
              <p role="alert" className="rounded-lg border border-stop-500/50 bg-stop-500/10 px-3 py-2 text-xs text-stop-500">
                Esta copia de LIVEPLAYER no trae el separador (faltan los modelos). Instala la versión completa.
              </p>
            )}
            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={() => void choose()}
                disabled={!available}
                className="flex items-center gap-2 rounded-lg border border-ink-700 bg-ink-850 px-3 py-2 text-sm text-ink-100 hover:bg-ink-700 disabled:opacity-40"
              >
                <FileAudio size={16} /> {path ? "Cambiar archivo…" : "Elegir archivo…"}
              </button>
              <span className="min-w-0 flex-1 truncate text-sm text-ink-200" title={path ?? undefined} data-stems-file={fileName ?? ""}>
                {fileName ?? <span className="text-ink-400">Ningún archivo elegido</span>}
              </span>
            </div>
            <label className="flex items-center gap-3 text-xs text-ink-300">
              Compás (para acentuar el click)
              <select aria-label="Compás" value={meter} onChange={(e) => setMeter(e.target.value as TimeSignature)} className={field}>
                {TIME_SIGNATURES.map((t) => (
                  <option key={t.value} value={t.value}>
                    {t.label}
                  </option>
                ))}
              </select>
            </label>
            <p className="text-xs text-ink-400">
              Tarda varios minutos (en una laptop, aproximadamente el doble de lo que dura la canción). Al terminar podrás escuchar cada pista y guardar la canción.
            </p>
            {(pickError || status?.error) && (
              <p role="alert" className="rounded-lg border border-stop-500/50 bg-stop-500/10 px-3 py-2 text-xs text-stop-500">
                {pickError ?? status?.error}
              </p>
            )}
          </div>
        )}

        <footer className="flex items-center justify-end gap-3 border-t border-ink-800 px-6 py-4">
          {running ? (
            <>
              <button type="button" onClick={onCancelJob} className="rounded-lg border border-stop-500/60 px-4 py-2 text-sm text-stop-500 hover:bg-stop-500/10">
                Cancelar separación
              </button>
              <button type="button" onClick={onClose} className="rounded-lg border border-ink-700 px-4 py-2 text-sm text-ink-200 hover:bg-ink-800">
                Seguir en segundo plano
              </button>
            </>
          ) : (
            <>
              <button type="button" onClick={onClose} className="rounded-lg border border-ink-700 px-4 py-2 text-sm text-ink-200 hover:bg-ink-800">
                Cerrar
              </button>
              <button
                type="button"
                onClick={() => void start()}
                disabled={!path || !available || starting}
                className="rounded-lg border border-go-500 bg-go-500/20 px-5 py-2 text-sm font-semibold text-go-400 hover:bg-go-500/30 disabled:opacity-40"
              >
                {starting ? "Iniciando…" : "Separar"}
              </button>
            </>
          )}
        </footer>
      </div>
    </div>
  );
}
