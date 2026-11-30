import { useEffect, useState } from "react";
import { api } from "../lib/api";

const memo = new Map<string, Promise<string | null>>();

function loadFavicon(projectId: string): Promise<string | null> {
  let pending = memo.get(projectId);
  if (!pending) {
    pending = api.projectFavicon(projectId).catch(() => null);
    memo.set(projectId, pending);
  }
  return pending;
}

interface ProjectIconProps {
  projectId: string;
  name: string;
}

/** Mostly-black logos vanish on the dark sidebar: such icons get a light tile. */
function isDarkIcon(img: HTMLImageElement): boolean {
  const size = 16;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const context = canvas.getContext("2d");
  if (!context) return false;
  try {
    context.drawImage(img, 0, 0, size, size);
    const { data } = context.getImageData(0, 0, size, size);
    let weight = 0;
    let luminance = 0;
    for (let i = 0; i < data.length; i += 4) {
      const alpha = data[i + 3] / 255;
      weight += alpha;
      luminance += alpha * (0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2]);
    }
    return weight > 0 && luminance / weight < 70;
  } catch {
    return false;
  }
}

/** The sidebar zone already says the status: the icon is just the project. */
export function ProjectIcon({ projectId, name }: ProjectIconProps) {
  const [src, setSrc] = useState<string | null>(null);
  const [dark, setDark] = useState(false);

  useEffect(() => {
    let alive = true;
    loadFavicon(projectId).then((icon) => {
      if (alive) setSrc(icon);
    });
    return () => {
      alive = false;
    };
  }, [projectId]);

  const initial = (name.trim().charAt(0) || "?").toUpperCase();

  return (
    <span className="relative h-5 w-5 flex-shrink-0">
      {src ? (
        <img
          src={src}
          alt=""
          width={20}
          height={20}
          draggable={false}
          className={`h-5 w-5 rounded object-contain ${dark ? "bg-paper/90 p-0.5" : ""}`}
          onLoad={(event) => setDark(isDarkIcon(event.currentTarget))}
          onError={() => setSrc(null)}
        />
      ) : (
        <span className="bg-obsidian text-mist flex h-5 w-5 items-center justify-center rounded text-[11px] font-semibold">
          {initial}
        </span>
      )}
    </span>
  );
}
