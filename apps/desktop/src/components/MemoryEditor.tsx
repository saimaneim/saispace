import { type FormEvent, useEffect, useState } from "react";
import { api, formatError } from "../lib/api";
import type { Memory, MemoryKind } from "../lib/types";
import { cn } from "../lib/utils";
import { MEMORY_KIND_LABELS } from "./MemoryKindBadge";
import { Button } from "./ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "./ui/dialog";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "./ui/select";
import { t } from "../lib/i18n";

export interface MemoryEditorProps {
  memory: Memory | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSaved: (updated: Memory) => void;
}

const inputClass =
  "h-9 px-3 text-sm bg-obsidian text-paper placeholder:text-fog rounded-md focus:outline-none focus-visible:ring-2 focus-visible:ring-accent/40 transition-colors duration-[120ms]";

export function MemoryEditor({ memory, open, onOpenChange, onSaved }: MemoryEditorProps) {
  const [title, setTitle] = useState("");
  const [kind, setKind] = useState<MemoryKind>("note");
  const [topic, setTopic] = useState("");
  const [content, setContent] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  useEffect(() => {
    if (memory) {
      setTitle(memory.title);
      setKind(memory.kind);
      setTopic(memory.topic_key ?? "");
      setContent(memory.content);
      setError(null);
    }
  }, [memory]);

  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (!memory) return;
    setIsSaving(true);
    setError(null);
    try {
      const updated = await api.updateMemory(memory.id, {
        title: title.trim(),
        kind,
        topic_key: topic.trim(),
        content,
      });
      onSaved(updated);
      onOpenChange(false);
    } catch (err) {
      setError(formatError(err));
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-2xl">
        <form onSubmit={submit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>{t("Edit memory")}</DialogTitle>
            <DialogDescription className="sr-only">
              {t("Edit the title, kind, topic and content of the memory.")}
            </DialogDescription>
          </DialogHeader>

          <div className="flex flex-col gap-3">
            <div className="flex flex-col gap-1.5">
              <label htmlFor="memory-title" className="text-fog text-xs font-medium">
                {t("Title")}
              </label>
              <input
                id="memory-title"
                value={title}
                onChange={(e) => setTitle(e.target.value)}
                placeholder={t("Memory title…")}
                aria-label={t("Title")}
                className={inputClass}
                required
              />
            </div>

            <div className="grid grid-cols-2 gap-3">
              <div className="flex flex-col gap-1.5">
                <label htmlFor="memory-kind" className="text-fog text-xs font-medium">
                  {t("Kind")}
                </label>
                <Select value={kind} onValueChange={(val) => setKind(val as MemoryKind)}>
                  <SelectTrigger id="memory-kind" aria-label={t("Memory kind")}>
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {(Object.keys(MEMORY_KIND_LABELS) as MemoryKind[]).map((k) => (
                      <SelectItem key={k} value={k}>
                        {MEMORY_KIND_LABELS[k]}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>

              <div className="flex flex-col gap-1.5">
                <label htmlFor="memory-topic" className="text-fog text-xs font-medium">
                  {t("Topic (optional)")}
                </label>
                <input
                  id="memory-topic"
                  value={topic}
                  onChange={(e) => setTopic(e.target.value)}
                  placeholder={t("e.g. arch/auth")}
                  aria-label={t("Topic")}
                  spellCheck={false}
                  className={cn(inputClass, "font-mono")}
                />
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <label htmlFor="memory-content" className="text-fog text-xs font-medium">
                {t("Content")}
              </label>
              <textarea
                id="memory-content"
                value={content}
                onChange={(e) => setContent(e.target.value)}
                placeholder={t("Content in Markdown or What:/Why:/Where:/Learned:…")}
                aria-label={t("Content")}
                className="bg-obsidian text-paper placeholder:text-fog focus-visible:ring-accent/40 h-60 max-h-[45vh] w-full resize-y rounded-md p-3.5 font-mono text-sm leading-relaxed transition-colors duration-[120ms] focus:outline-none focus-visible:ring-2"
                required
              />
            </div>
          </div>

          {error && (
            <p className="text-coral-red text-sm break-words" role="alert">
              {error}
            </p>
          )}

          <DialogFooter>
            <Button
              type="button"
              variant="secondary"
              onClick={() => onOpenChange(false)}
              disabled={isSaving}
            >
              {t("Cancel")}
            </Button>
            <Button type="submit" variant="default" disabled={isSaving}>
              {isSaving ? t("Saving…") : t("Save")}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
