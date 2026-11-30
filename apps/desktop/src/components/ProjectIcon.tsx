import { useEffect, useState } from "react";
import { api } from "../lib/api";

const memo = new Map<string, Promise<string | null>>();

function loadIcon(projectId: string): Promise<string | null> {
  let pending = memo.get(projectId);
  if (!pending) {
    pending = api
      .projectFavicon(projectId)
      .then((src) => (src ? prepareIcon(src) : null))
      .catch(() => null);
    memo.set(projectId, pending);
  }
  return pending;
}

function decode(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = reject;
    img.src = src;
  });
}

const SAMPLE = 64;
const OUTPUT = 40;
/** Wordmarks wider than this are unreadable at 20px: the initial reads better. */
const MAX_ASPECT = 2.2;

/**
 * Crops to the part of the logo that shows on the dark sidebar, so every icon
 * fills the same square. Wordmarks and dark-on-transparent logos give `null`
 * (the initial reads better). Falls back to the raw icon when the canvas
 * cannot be read.
 */
async function prepareIcon(src: string): Promise<string | null> {
  const img = await decode(src);
  const canvas = document.createElement("canvas");
  canvas.width = SAMPLE;
  canvas.height = SAMPLE;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  if (!context) return src;

  const ratio = (img.naturalWidth || SAMPLE) / (img.naturalHeight || SAMPLE);
  const width = ratio >= 1 ? SAMPLE : SAMPLE * ratio;
  const height = ratio >= 1 ? SAMPLE / ratio : SAMPLE;
  context.drawImage(img, (SAMPLE - width) / 2, (SAMPLE - height) / 2, width, height);

  let data: Uint8ClampedArray;
  try {
    data = context.getImageData(0, 0, SAMPLE, SAMPLE).data;
  } catch {
    return src;
  }

  let transparentPixels = 0;
  for (let i = 3; i < data.length; i += 4) {
    if (data[i] < 24) transparentPixels++;
  }
  // On a transparent background only bright artwork shows on the sidebar.
  const seeThrough = transparentPixels / (SAMPLE * SAMPLE) > 0.25;

  let [left, top, right, bottom] = [SAMPLE, SAMPLE, -1, -1];
  let opaque = 0;
  let visible = 0;
  for (let y = 0; y < SAMPLE; y++) {
    for (let x = 0; x < SAMPLE; x++) {
      const i = (y * SAMPLE + x) * 4;
      if (data[i + 3] < 24) continue;
      opaque++;
      const luminance = 0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2];
      if (seeThrough && luminance < 80) continue;
      visible++;
      left = Math.min(left, x);
      right = Math.max(right, x);
      top = Math.min(top, y);
      bottom = Math.max(bottom, y);
    }
  }
  if (visible === 0 || visible / opaque < 0.2) return null;

  const boxWidth = right - left + 1;
  const boxHeight = bottom - top + 1;
  if (boxWidth / boxHeight > MAX_ASPECT) return null;

  const side = Math.max(boxWidth, boxHeight);
  const out = document.createElement("canvas");
  out.width = OUTPUT;
  out.height = OUTPUT;
  const outContext = out.getContext("2d");
  if (!outContext) return src;
  outContext.imageSmoothingQuality = "high";
  const scale = OUTPUT / side;
  outContext.drawImage(
    img,
    ((SAMPLE - width) / 2 - left + (side - boxWidth) / 2) * scale,
    ((SAMPLE - height) / 2 - top + (side - boxHeight) / 2) * scale,
    width * scale,
    height * scale,
  );
  return out.toDataURL("image/png");
}

interface ProjectIconProps {
  projectId: string;
  name: string;
}

/** The sidebar zone already says the status: the icon is just the project. */
export function ProjectIcon({ projectId, name }: ProjectIconProps) {
  const [icon, setIcon] = useState<string | null>(null);

  useEffect(() => {
    let alive = true;
    loadIcon(projectId).then((prepared) => {
      if (alive) setIcon(prepared);
    });
    return () => {
      alive = false;
    };
  }, [projectId]);

  const initial = (name.trim().charAt(0) || "?").toUpperCase();

  return (
    <span className="relative h-5 w-5 flex-shrink-0">
      {icon ? (
        <img
          src={icon}
          alt=""
          width={20}
          height={20}
          draggable={false}
          className="h-5 w-5 rounded object-contain"
          onError={() => setIcon(null)}
        />
      ) : (
        <span className="bg-obsidian text-mist flex h-5 w-5 items-center justify-center rounded text-[11px] font-semibold">
          {initial}
        </span>
      )}
    </span>
  );
}
