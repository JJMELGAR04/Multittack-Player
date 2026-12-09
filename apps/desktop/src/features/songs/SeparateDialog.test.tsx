import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { LibrarySong, StemStatus } from "@/lib/ipc/types";
import { formatEta, SeparateDialog } from "./SeparateDialog";
import { isSeparated } from "./SongsPage";

afterEach(cleanup);

const idle: StemStatus = {
  available: true,
  running: false,
  stage: "",
  progress: 0,
  elapsedSec: 0,
  etaSec: null,
  sourceName: "",
  error: null,
  draft: null,
};

describe("separate dialog", () => {
  it("needs a file before separating", () => {
    render(<SeparateDialog status={idle} onStart={vi.fn()} onCancelJob={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole("button", { name: "Separar" })).toHaveProperty("disabled", true);
    expect(screen.getByText("Ningún archivo elegido")).toBeTruthy();
  });

  it("explains when this copy has no models", () => {
    render(<SeparateDialog status={{ ...idle, available: false }} onStart={vi.fn()} onCancelJob={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole("alert").textContent).toContain("no trae el separador");
    expect(screen.getByRole("button", { name: /Elegir archivo/ })).toHaveProperty("disabled", true);
  });

  it("shows progress, stage and time left while running, and can cancel", () => {
    const onCancelJob = vi.fn();
    const onClose = vi.fn();
    render(
      <SeparateDialog
        status={{ ...idle, running: true, stage: "drums", progress: 0.42, etaSec: 185, sourceName: "Misery Business.mp3" }}
        onStart={vi.fn()}
        onCancelJob={onCancelJob}
        onClose={onClose}
      />,
    );
    expect(screen.getByText("Misery Business.mp3")).toBeTruthy();
    expect(screen.getByText("Separando la batería")).toBeTruthy();
    expect(screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("42");
    expect(screen.getByText("faltan 3 minutos aprox.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Cancelar separación" }));
    expect(onCancelJob).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Seguir en segundo plano" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("shows the error of the last attempt", () => {
    render(<SeparateDialog status={{ ...idle, error: "Formato no soportado" }} onStart={vi.fn()} onCancelJob={vi.fn()} onClose={vi.fn()} />);
    expect(screen.getByRole("alert").textContent).toContain("Formato no soportado");
  });
});

describe("helpers", () => {
  it("formats the time left", () => {
    expect(formatEta(null)).toContain("calculando");
    expect(formatEta(40)).toBe("falta menos de un minuto");
    expect(formatEta(70)).toBe("falta 1 minuto aprox.");
    expect(formatEta(330)).toBe("faltan 6 minutos aprox.");
  });

  it("tells separated songs from zip imports", () => {
    const s = (sourceArchive: string | null) => ({ sourceArchive }) as Pick<LibrarySong, "sourceArchive">;
    expect(isSeparated(s("C:\\Musica\\Song.mp3"))).toBe(true);
    expect(isSeparated(s("C:\\Musica\\Song.ZIP"))).toBe(false);
    expect(isSeparated(s(null))).toBe(false);
  });
});
