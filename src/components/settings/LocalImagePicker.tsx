import { useRef, useState, type ReactNode } from "react";
import { toast } from "sonner";
import { useAppTranslation } from "@/shared/useAppTranslation";
import { IMAGE_LIMIT_BYTES } from "@/shared/LegacyAppearance";

const extensions = ["png", "jpg", "jpeg", "webp", "gif"];

// Android's document picker can return a content URI without a file extension.
function imageType(header: Uint8Array) {
  const magic = String.fromCharCode(...header);
  if (magic.startsWith("\x89PNG\r\n\x1a\n")) return "image/png";
  if (magic.startsWith("\xff\xd8\xff")) return "image/jpeg";
  if (magic.startsWith("RIFF") && magic.slice(8, 12) === "WEBP") return "image/webp";
  if (magic.startsWith("GIF87a") || magic.startsWith("GIF89a")) return "image/gif";
  return null;
}

/** Use the same local picker and size limit for backgrounds and plugin banners. */
export function LocalImagePicker({
  label,
  onSelect,
  className,
  children,
}: {
  label: string;
  onSelect: (image: string) => void;
  className: string;
  children: ReactNode;
}) {
  const { t } = useAppTranslation();
  const input = useRef<HTMLInputElement>(null);
  const [busy, setBusy] = useState(false);

  const choose = async (file?: File) => {
    if (!file && !__WITH_TAURI__) {
      input.current?.click();
      return;
    }
    setBusy(true);
    try {
      let source: Blob;
      if (file) {
        source = file;
      } else {
        const { open } = await import("@tauri-apps/plugin-dialog");
        const path = await open({
          title: label,
          multiple: false,
          filters: [{ name: label, extensions }],
        });
        if (!path) return;
        const { readFile } = await import("@tauri-apps/plugin-fs");
        source = new Blob([await readFile(path)]);
      }
      if (source.size > IMAGE_LIMIT_BYTES) {
        toast.error(t("settings.ui.backgroundImageTooLarge"));
        return;
      }
      const mime = imageType(new Uint8Array(await source.slice(0, 12).arrayBuffer()));
      if (!mime) {
        toast.error(t("settings.ui.backgroundImageInvalidType"));
        return;
      }
      const url = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onerror = () => reject(reader.error);
        reader.onload = () => resolve(String(reader.result));
        reader.readAsDataURL(source.slice(0, source.size, mime));
      });
      // Decode before publishing so a corrupt image cannot replace a working one.
      const image = new Image();
      image.src = url;
      await image.decode();
      onSelect(url);
    } catch (error) {
      toast.error(t("settings.ui.backgroundImageReadFailed"), {
        description: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setBusy(false);
    }
  };

  return (
    <>
      <input
        ref={input}
        type="file"
        accept={extensions.map((ext) => "." + ext).join(",")}
        className="hidden"
        aria-label={label}
        onChange={(event) => {
          const file = event.target.files?.[0];
          event.target.value = "";
          if (file) void choose(file);
        }}
      />
      <button type="button" disabled={busy} className={className} onClick={() => void choose()}>
        {children}
        {label}
      </button>
    </>
  );
}
