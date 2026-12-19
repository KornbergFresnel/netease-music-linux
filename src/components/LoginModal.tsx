import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { QRCodeSVG } from "qrcode.react";
import { CheckCircle2, Loader2, RefreshCw, Smartphone, X } from "lucide-react";
import { tauri } from "../api/tauri";
import { useAuthStore } from "../stores/auth";

type LoginStatus = "loading" | "waiting" | "scanned" | "expired" | "success" | "error";

const POLL_INTERVAL_MS = 2000;

export function LoginModal() {
  const open = useAuthStore((s) => s.loginOpen);
  const closeLogin = useAuthStore((s) => s.closeLogin);
  const loginOpen = open;

  const queryClient = useQueryClient();
  const [nonce, setNonce] = useState(0);
  const [qrUrl, setQrUrl] = useState<string | null>(null);
  const [status, setStatus] = useState<LoginStatus>("loading");
  const [message, setMessage] = useState("");
  const [error, setError] = useState<string | null>(null);

  // 打开时生成二维码并轮询扫码状态；关闭 / 刷新（nonce 变化）时清理
  useEffect(() => {
    if (!loginOpen) return;
    let cancelled = false;
    let timer: number | undefined;

    setQrUrl(null);
    setStatus("loading");
    setMessage("");
    setError(null);

    const start = async () => {
      try {
        const qr = await tauri.ncmLoginQrStart();
        if (cancelled) return;
        setQrUrl(qr.url);
        setStatus("waiting");
        setMessage("请使用网易云音乐 App 扫描二维码登录");

        const poll = async () => {
          if (cancelled) return;
          try {
            const result = await tauri.ncmLoginQrCheck(qr.key);
            if (cancelled) return;
            if (result.code === 800) {
              setStatus("expired");
              setMessage("二维码已过期，请点击刷新");
              return;
            }
            if (result.code === 802) {
              setStatus("scanned");
              setMessage(
                result.nickname
                  ? `${result.nickname}，请在手机上确认登录`
                  : "已扫码，请在手机上确认登录",
              );
            } else if (result.code === 803) {
              setStatus("success");
              setMessage(result.nickname ? `登录成功，欢迎 ${result.nickname}` : "登录成功");
              await useAuthStore.getState().refresh();
              void queryClient.invalidateQueries({ queryKey: ["userPlaylists"] });
              void queryClient.invalidateQueries({ queryKey: ["recommendSongs"] });
              timer = window.setTimeout(() => {
                if (!cancelled) closeLogin();
              }, 900);
              return;
            } else {
              setStatus("waiting");
              if (result.message && result.message !== "ok") setMessage(result.message);
            }
          } catch (err) {
            if (!cancelled) setMessage(`状态查询失败：${String(err)}`);
          }
          if (!cancelled) timer = window.setTimeout(poll, POLL_INTERVAL_MS);
        };
        timer = window.setTimeout(poll, 1200);
      } catch (err) {
        if (cancelled) return;
        setStatus("error");
        setError(String(err));
      }
    };

    void start();
    return () => {
      cancelled = true;
      if (timer) window.clearTimeout(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [loginOpen, nonce]);

  // Esc 关闭
  useEffect(() => {
    if (!loginOpen) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") closeLogin();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [loginOpen, closeLogin]);

  if (!loginOpen) return null;

  const refreshQr = () => setNonce((n) => n + 1);

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-sm"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) closeLogin();
      }}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label="扫码登录网易云音乐"
        className="relative w-full max-w-sm rounded-2xl border border-border bg-surface p-6 shadow-2xl"
      >
        <button
          type="button"
          aria-label="关闭"
          onClick={closeLogin}
          className="absolute top-3 right-3 rounded-full p-1.5 text-muted transition-colors hover:bg-hover hover:text-text"
        >
          <X className="size-4" />
        </button>

        <div className="flex items-center gap-2">
          <Smartphone className="size-5 text-accent" />
          <h2 className="text-base font-semibold">扫码登录</h2>
        </div>
        <p className="mt-1 text-xs text-muted">
          打开网易云音乐 App → 扫一扫，登录态将安全保存在系统钥匙串中
        </p>

        <div className="mt-5 flex flex-col items-center">
          <div className="relative flex size-48 items-center justify-center overflow-hidden rounded-xl border border-border bg-white p-3">
            {status === "loading" ? (
              <Loader2 className="size-8 animate-spin text-neutral-400" />
            ) : qrUrl ? (
              <>
                <QRCodeSVG value={qrUrl} size={168} marginSize={0} level="M" fgColor="#111111" bgColor="#ffffff" />
                {status === "expired" || status === "error" ? (
                  <div className="absolute inset-0 flex flex-col items-center justify-center gap-2 bg-white/90 text-neutral-700">
                    <span className="text-xs font-medium">
                      {status === "expired" ? "二维码已过期" : "二维码加载失败"}
                    </span>
                    <button
                      type="button"
                      onClick={refreshQr}
                      className="flex items-center gap-1 rounded-lg bg-accent px-3 py-1.5 text-xs font-medium text-white hover:bg-accent-hover"
                    >
                      <RefreshCw className="size-3.5" />
                      刷新二维码
                    </button>
                  </div>
                ) : null}
              </>
            ) : (
              <span className="text-xs text-neutral-400">暂无二维码</span>
            )}
          </div>

          <div className="mt-4 flex min-h-10 items-center gap-2 text-center text-sm">
            {status === "success" ? (
              <>
                <CheckCircle2 className="size-4 shrink-0 text-emerald-500" />
                <span className="text-text">{message}</span>
              </>
            ) : (
              <span className={status === "error" || status === "expired" ? "text-accent" : "text-muted"}>
                {error ?? message}
              </span>
            )}
          </div>

          {status === "waiting" || status === "scanned" ? (
            <button
              type="button"
              onClick={refreshQr}
              className="mt-1 flex items-center gap-1.5 rounded-lg px-2 py-1 text-xs text-muted transition-colors hover:bg-hover hover:text-text"
            >
              <RefreshCw className="size-3.5" />
              刷新二维码
            </button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
