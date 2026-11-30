import { type ClassValue, clsx } from "clsx";
import { twMerge } from "tailwind-merge";
import { t } from "./i18n";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

export function formatTimeAgo(isoString: string): string {
  const date = new Date(isoString);
  const now = new Date();
  const diffInSeconds = Math.floor((now.getTime() - date.getTime()) / 1000);

  if (diffInSeconds < 10) return t("now");
  if (diffInSeconds < 60) return t("{n}s ago", { n: diffInSeconds });
  const minutes = Math.floor(diffInSeconds / 60);
  if (minutes < 60) return t("{n}m ago", { n: minutes });
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return t("{n}h ago", { n: hours });
  const days = Math.floor(hours / 24);
  return t("{n}d ago", { n: days });
}
