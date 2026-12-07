(function (host) {
  "use strict";

  // 페이지 레이아웃 ▸ 페이지 설정 ▸ 배경 / 배경 삭제 (PD-470).
  // Stores a PNG/JPEG background picture per worksheet (`layout.background`), renders it tiled behind
  // `#sheet-grid` on screen only (excluded from print/PDF per ECMA-376 §18.3.1.67 `<picture>`),
  // and supports 1-step sheetHistory undo/redo with sheet protection guard.
  const DIALOG = "sheet-bg-dialog";
  const MAX_BYTES = 32 * 1024 * 1024;

  function createSheetBgUi(deps) {
    const {
      document,
      getActiveSheetName,
      getActiveModule,
      commitIfEditing,
      focusAnchor,
      enqueueWorkspaceHistoryOp,
      drainInFlightSheetWork,
      sheetHistory,
      kit,
      say,
    } = deps;

    const layoutApi = host.__EASYOFFICE_SHEET_LAYOUT__;
    const utils = host.__EASYOFFICE_SHEET_UTILS__;
    const $ = (id) => document.getElementById(id);

    let bound = false;
    let pending = null;

    function isProtected(sheet, notify) {
      const guard = host.__EASYOFFICE_SHEET_PROTECT__;
      if (!guard?.isOn(sheet)) return false;
      if (notify) {
        guard.alertBlocked?.();
        say("보호된 시트에서는 배경을 변경할 수 없습니다.");
      }
      return true;
    }

    function dataUrlOf(bg) {
      if (!bg) return "";
      const base64 = (bg.imageId ? utils?.getDocImage(bg.imageId)?.base64 : "") || bg.data || "";
      if (!base64) return "";
      const mime = bg.mime === "image/jpeg" ? "image/jpeg" : "image/png";
      return `data:${mime};base64,${base64}`;
    }

    function syncLayer() {
      const layer = $("sheet-bg-layer");
      const pane = $("pane-sheet");
      const sheet = getActiveSheetName();
      const active = getActiveModule() === "SHEET";
      const bg = active ? layoutApi.backgroundOf(sheet) : null;
      const url = bg ? dataUrlOf(bg) : "";
      if (layer) {
        if (url) {
          layer.style.setProperty("--sheet-bg-url", `url("${url}")`);
          layer.hidden = false;
        } else {
          layer.style.removeProperty("--sheet-bg-url");
          layer.hidden = true;
        }
      }
      if (pane) pane.dataset.hasBg = url ? "on" : "";
    }

    async function setBackground(sheet, rawBg) {
      if (isProtected(sheet, true)) return { ok: false, error: "보호된 시트에서는 배경을 변경할 수 없습니다." };
      let normalized = null;
      if (rawBg) {
        try {
          normalized = layoutApi.backgroundFromJson(rawBg);
        } catch (err) {
          const msg = err?.message || "배경 그림이 올바르지 않습니다.";
          say(msg);
          return { ok: false, error: msg };
        }
      }
      await enqueueWorkspaceHistoryOp(async () => {
        await drainInFlightSheetWork();
        commitIfEditing?.();
        const step = sheetHistory.begin({ parts: ["sheetLayout"] });
        layoutApi.setBackground(sheet, normalized);
        sheetHistory.commit(step);
      });
      syncLayer();
      say(normalized ? "배경 적용" : "배경 삭제");
      return { ok: true, background: normalized };
    }

    function updatePreview(bg) {
      const box = $("sheet-bg-preview");
      const meta = $("sheet-bg-meta");
      const clearBtn = $("btn-sheet-bg-clear");
      const url = dataUrlOf(bg);
      if (box) {
        if (url) {
          box.style.setProperty("--sheet-bg-preview-url", `url("${url}")`);
          box.dataset.hasImage = "on";
        } else {
          box.style.removeProperty("--sheet-bg-preview-url");
          box.dataset.hasImage = "";
        }
      }
      if (meta) {
        meta.textContent = bg ? `${bg.widthPx} × ${bg.heightPx} px` : "선택된 배경 없음";
      }
      if (clearBtn) clearBtn.disabled = !layoutApi.backgroundOf(getActiveSheetName()) && !pending;
    }

    function decodeFile(file) {
      return new Promise((resolve, reject) => {
        if (!file) return reject(new Error("파일이 선택되지 않았습니다."));
        if (typeof file.size === "number" && file.size > MAX_BYTES) {
          return reject(new Error("배경 그림 크기가 32MB 한도를 초과했습니다."));
        }
        const reader = new host.FileReader();
        reader.onload = () => {
          try {
            const raw = String(reader.result || "");
            const comma = raw.indexOf(",");
            const base64 = (comma >= 0 ? raw.slice(comma + 1) : raw).replace(/\s+/g, "");
            if (!base64 || !/^[A-Za-z0-9+/]*={0,2}$/.test(base64)) {
              return reject(new Error("배경 그림 Base64 데이터가 올바르지 않습니다."));
            }
            const u8 = utils.base64ToBytes(base64);
            if (!u8.length || u8.length > MAX_BYTES) return reject(new Error("배경 그림 크기가 허용 범위를 벗어났습니다."));
            const hdr = layoutApi.parseImageHeader(u8);
            if (!hdr) return reject(new Error("PNG 또는 JPEG 그림만 배경으로 설정할 수 있습니다."));
            const areaErr = utils.imageAreaProblem?.(hdr);
            if (areaErr) return reject(new Error(areaErr));
            const mime = hdr.format === "jpg" ? "image/jpeg" : "image/png";
            resolve({ mime, data: base64, widthPx: hdr.widthPx, heightPx: hdr.heightPx });
          } catch (err) {
            reject(err);
          }
        };
        reader.onerror = () => reject(new Error("그림 파일을 읽지 못했습니다."));
        reader.readAsDataURL(file);
      });
    }

    function open() {
      ensureBound();
      const sheet = getActiveSheetName();
      if (isProtected(sheet, true)) return false;
      pending = null;
      const input = $("sheet-bg-file");
      if (input) input.value = "";
      kit.note("sheet-bg-status", "");
      updatePreview(layoutApi.backgroundOf(sheet));
      if (!kit.openDialog(DIALOG)) return false;
      $("btn-sheet-bg-pick")?.focus?.();
      return true;
    }

    async function clearBackground() {
      const sheet = getActiveSheetName();
      if (!layoutApi.backgroundOf(sheet)) {
        say("설정된 배경이 없습니다.");
        return false;
      }
      const res = await setBackground(sheet, null);
      focusAnchor?.();
      return res.ok;
    }

    function ensureBound() {
      if (bound) return;
      bound = true;
      $("btn-sheet-bg-pick")?.addEventListener("click", () => $("sheet-bg-file")?.click?.());
      $("sheet-bg-file")?.addEventListener("change", (ev) => {
        const file = ev.target?.files?.[0];
        if (!file) return;
        kit.note("sheet-bg-status", "");
        void decodeFile(file).then(
          (decoded) => {
            pending = decoded;
            updatePreview(decoded);
          },
          (err) => {
            pending = null;
            kit.note("sheet-bg-status", err?.message || "그림 파일을 읽지 못했습니다.");
            updatePreview(layoutApi.backgroundOf(getActiveSheetName()));
          }
        );
      });
      $("btn-sheet-bg-apply")?.addEventListener("click", () => {
        if (!pending) {
          kit.note("sheet-bg-status", "배경 그림 파일이 선택되지 않았습니다.");
          return;
        }
        const target = pending;
        pending = null;
        kit.closeDialog(DIALOG);
        void setBackground(getActiveSheetName(), target).then(() => focusAnchor?.());
      });
      $("btn-sheet-bg-clear")?.addEventListener("click", () => {
        pending = null;
        kit.closeDialog(DIALOG);
        void clearBackground();
      });
      layoutApi.onChange(syncLayer);
    }

    const actions = {
      "page-background": () => Promise.resolve(open()),
      "page-background-clear": () => clearBackground(),
    };

    const api = { bind: ensureBound, actions, open, setBackground, clearBackground, syncLayer };
    host.__EASYOFFICE_SHEET_BG__ = api;
    return api;
  }

  host.__EASYOFFICE_CREATE_SHEET_BG_UI__ = createSheetBgUi;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
