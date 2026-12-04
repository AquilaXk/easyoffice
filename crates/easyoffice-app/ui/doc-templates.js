(function (host) {
  "use strict";

  // Clean-room Korean WordprocessingML document template gallery + `.dotx` opener (`PD-426`).
  // Zero third-party assets: each built-in template is original structured DOM content.
  const TEMPLATES = Object.freeze([
    {
      id: "blank",
      name: "빈 문서",
      category: "기본",
      blocks: [{ tag: "p", text: "" }],
    },
    {
      id: "report",
      name: "업무 보고서",
      category: "보고",
      blocks: [
        { tag: "h1", text: "업무 추진 보고서" },
        { tag: "p", text: "작성일: 2026-12-02  |  작성자: 홍길동  |  부서: 기획팀" },
        { tag: "h2", text: "1. 추진 배경" },
        { tag: "p", text: "핵심 배경과 목표를 간략히 정리합니다." },
        { tag: "h2", text: "2. 주요 현황" },
        {
          tag: "table",
          rows: [
            ["항목", "계획", "실적", "비고"],
            ["1단계", "100%", "100%", "완료"],
            ["2단계", "100%", "85%", "진행 중"],
          ],
        },
        { tag: "h2", text: "3. 향후 계획" },
        { tag: "p", text: "세부 일정 및 담당자 배정 내용을 기록합니다." },
      ],
    },
    {
      id: "minutes",
      name: "회의록",
      category: "회의",
      blocks: [
        { tag: "h1", text: "회의록" },
        {
          tag: "table",
          rows: [
            ["일시", "2026-12-02 10:00", "장소", "대회의실"],
            ["참석자", "김철수, 이영희, 박민수", "작성자", "홍길동"],
          ],
        },
        { tag: "h2", text: "안건 및 논의 내용" },
        { tag: "p", text: "1) 주요 안건 요약" },
        { tag: "h2", text: "결정 사항 및 후속 조치" },
        { tag: "p", text: "- 담당자 / 기한 / 실행 항목" },
      ],
    },
    {
      id: "resume",
      name: "이력서",
      category: "인사",
      blocks: [
        { tag: "h1", text: "이 력 서" },
        {
          tag: "table",
          rows: [
            ["성명", "홍길동", "연락처", "010-0000-0000"],
            ["이메일", "name@example.com", "지원 분야", "소프트웨어 개발"],
          ],
        },
        { tag: "h2", text: "경력 사항" },
        { tag: "p", text: "2023.03 ~ 현재 | OO기업 | 주요 프로젝트 수행" },
        { tag: "h2", text: "학력 및 자격" },
        { tag: "p", text: "OO대학교 컴퓨터공학과 졸업" },
      ],
    },
    {
      id: "proposal",
      name: "기안문",
      category: "공문",
      blocks: [
        { tag: "h1", text: "기 안 문" },
        {
          tag: "table",
          rows: [
            ["문서번호", "기획-2026-001", "시행일자", "2026-12-02"],
            ["수신", "내부 결재", "제목", "업무 시스템 도입 검토(안)"],
          ],
        },
        { tag: "h2", text: "1. 목적" },
        { tag: "p", text: "기안 목적 및 필요성을 기재합니다." },
        { tag: "h2", text: "2. 세부 내용" },
        { tag: "p", text: "추진 내용, 예산 및 기대 효과를 정리합니다." },
      ],
    },
  ]);

  let bound = false;
  let selectedId = "report";
  let activeEnv = null;

  function buildTemplateNodes(doc, tpl) {
    const out = [];
    for (const blk of tpl.blocks) {
      if (blk.tag === "table") {
        const tbl = doc.createElement("table");
        tbl.className = "doc-inline-table";
        const tbody = doc.createElement("tbody");
        for (const r of blk.rows) {
          const tr = doc.createElement("tr");
          for (const cellText of r) {
            const td = doc.createElement("td");
            td.textContent = cellText;
            tr.appendChild(td);
          }
          tbody.appendChild(tr);
        }
        tbl.appendChild(tbody);
        out.push(tbl);
      } else {
        const node = doc.createElement(blk.tag);
        node.textContent = blk.text;
        out.push(node);
      }
    }
    if (out.length === 0) out.push(doc.createElement("p"));
    return out;
  }

  // The built-in templates, then the ones saved with 템플릿으로 별도 저장 (`pages-templates.js`).
  const allTemplates = () => [...TEMPLATES, ...(host.__EASYOFFICE_PAGES_TEMPLATES__?.list() ?? [])];

  function applyTemplate(doc, id, env) {
    const tpl = allTemplates().find((t) => t.id === id) || TEMPLATES[0];
    const editor = doc.getElementById("doc-editor");
    if (!editor || !tpl) return false;
    const preserved = Array.from(editor.children || []).filter((el) => {
      const tag = String(el.tagName || "").toUpperCase();
      return tag === "FOOTER" || el.id === "hwp-manuscript-preview" || Boolean(el.dataset && (el.dataset.eoHf !== undefined || el.dataset.eoNotes !== undefined || el.dataset.eoComments !== undefined));
    });
    const run = () => {
      const nodes = buildTemplateNodes(doc, tpl);
      editor.replaceChildren(...nodes, ...preserved);
      return { changed: true };
    };
    if (typeof env?.runs?.withUndo === "function") env.runs.withUndo(run);
    else run();
    host.__EASYOFFICE_OFFICE_PASSWORD__?.clearForModule?.("DOC");
    const fb = doc.getElementById("status-command-feedback");
    if (fb) fb.textContent = "서식 파일 적용: " + tpl.name;
    return true;
  }

  function renderList(doc) {
    const list = doc.getElementById("doc-template-list");
    if (!list) return;
    list.replaceChildren();
    for (const tpl of allTemplates()) {
      const btn = doc.createElement("button");
      btn.type = "button";
      btn.className = "doc-template-card" + (selectedId === tpl.id ? " selected" : "");
      btn.dataset.templateId = tpl.id;
      btn.setAttribute("aria-pressed", selectedId === tpl.id ? "true" : "false");
      const title = doc.createElement("span");
      title.className = "doc-template-name";
      title.textContent = tpl.name;
      const cat = doc.createElement("span");
      cat.className = "doc-template-cat";
      cat.textContent = tpl.category;
      btn.appendChild(title);
      btn.appendChild(cat);
      btn.addEventListener("click", () => {
        selectedId = tpl.id;
        renderList(doc);
      });
      btn.addEventListener("dblclick", () => {
        selectedId = tpl.id;
        confirmDialog(doc);
      });
      list.appendChild(btn);
    }
  }

  function confirmDialog(doc) {
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    applyTemplate(doc, selectedId, activeEnv);
    kit.closeDialog("doc-template-dialog");
  }

  function bindDialog(doc) {
    if (bound) return;
    bound = true;
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    doc.getElementById("btn-doc-template-ok")?.addEventListener("click", () => confirmDialog(doc));
    doc.getElementById("btn-doc-template-dotx")?.addEventListener("click", () => {
      doc.getElementById("doc-template-file-input")?.click?.();
    });
    doc.getElementById("doc-template-file-input")?.addEventListener("change", async (ev) => {
      const file = ev.target?.files?.[0];
      if (!file) return;
      ev.target.value = "";
      kit.closeDialog("doc-template-dialog");
      const maxBytes = host.__EASYOFFICE_FILE_OPEN_UTILS__?.MAX_FILE_BYTES || (10 * 1024 * 1024);
      if (typeof file.size === "number" && (!Number.isFinite(file.size) || file.size < 0 || file.size > maxBytes)) {
        const fb = doc.getElementById("status-command-feedback");
        if (fb) fb.textContent = "서식 파일 크기가 10 MiB 한도를 초과했습니다.";
        return;
      }
      const api = host.__EASYOFFICE_WORKSPACE_API__;
      if (api?.openDocumentFromBytes) {
        try {
          const bytes = new Uint8Array(await file.arrayBuffer());
          await api.openDocumentFromBytes(file.name, bytes);
        } catch {
          const fb = doc.getElementById("status-command-feedback");
          if (fb) fb.textContent = "서식 파일을 읽지 못했습니다.";
        }
      }
    });
    doc.getElementById("doc-template-dialog")?.querySelectorAll("[data-dialog-close]")?.forEach((b) =>
      b.addEventListener("click", () => kit.closeDialog("doc-template-dialog"))
    );
  }

  function openDialog(env) {
    const doc = env?.document;
    if (!doc) return false;
    activeEnv = env;
    bindDialog(doc);
    renderList(doc);
    const kit = host.__EASYOFFICE_CREATE_SHEET_DIALOG_KIT__(doc);
    kit.openDialog("doc-template-dialog");
    doc.getElementById("btn-doc-template-ok")?.focus?.();
    return true;
  }

  host.__EASYOFFICE_DOC_WORD_COMMANDS__?.register?.("doc-template-new", openDialog);
  host.__EASYOFFICE_DOC_TEMPLATES__ = { TEMPLATES, openDialog, applyTemplate };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
