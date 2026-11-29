"use client";

import { useEffect, useState } from "react";
import { resolveLegacyRedirect } from "@/lib/legacy-redirects";

const basePath = process.env.NEXT_PUBLIC_BASE_PATH || "";

export function LegacyRedirect() {
  const [target, setTarget] = useState<string | null>(null);

  useEffect(() => {
    const destination = resolveLegacyRedirect(window.location.pathname, basePath);
    if (!destination) return;
    setTarget(destination);
    window.location.replace(destination);
  }, []);

  if (target) {
    return (
      <main className="mx-auto flex min-h-[70vh] max-w-xl flex-col items-center justify-center px-6 py-16 text-center">
        <p className="text-sm font-medium text-fd-muted-foreground">BAAS Docs</p>
        <h1 className="mt-2 text-2xl font-semibold tracking-tight">
          页面已迁移 / Page Moved
        </h1>
        <p className="mt-3 text-sm text-fd-muted-foreground">
          正在跳转到新文档地址，若未自动跳转请点击下方链接。
        </p>
        <a
          href={target}
          className="mt-6 inline-flex items-center rounded-md bg-fd-primary px-4 py-2 text-sm font-medium text-fd-primary-foreground transition-opacity hover:opacity-90"
        >
          前往新页面 / Continue
        </a>
      </main>
    );
  }

  return (
    <main className="mx-auto flex min-h-[70vh] max-w-xl flex-col items-center justify-center px-6 py-16 text-center">
      <p className="text-sm font-medium text-fd-muted-foreground">404</p>
      <h1 className="mt-2 text-2xl font-semibold tracking-tight">
        页面未找到 / Page Not Found
      </h1>
      <p className="mt-3 text-sm text-fd-muted-foreground">
        该路径不存在或已随旧版文档站调整，请从文档首页重新进入。
      </p>
      <div className="mt-6 flex flex-wrap items-center justify-center gap-3">
        <a
          href={`${basePath}/docs/zh/`}
          className="inline-flex items-center rounded-md bg-fd-primary px-4 py-2 text-sm font-medium text-fd-primary-foreground transition-opacity hover:opacity-90"
        >
          中文文档
        </a>
        <a
          href={`${basePath}/docs/en/`}
          className="inline-flex items-center rounded-md border border-fd-border px-4 py-2 text-sm font-medium text-fd-foreground transition-colors hover:bg-fd-accent"
        >
          English Docs
        </a>
      </div>
    </main>
  );
}
