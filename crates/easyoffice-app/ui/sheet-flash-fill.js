(function (host) {
  "use strict";

  // 데이터 > 데이터 도구 > 빠른 채우기, Ctrl+E (PD-464). 활성 셀의 열이 채울 열이다. 왼쪽 이웃 열(없으면 오른쪽, 최대 8열)이 입력이고, 활성 셀이
  // 이어진 입력 자료 줄에서 이미 값이 적힌 줄이 예시, 빈 줄이 채울 자리다. 규칙은 엔진이 예시에서 찾고(분리·결합·대소문자·앞뒤 글자),
  // 찾지 못하면 아무것도 쓰지 않는다. 이미 값이 있는 칸은 건드리지 않는다.
  const MAX_INPUT_COLUMNS = 8;
  const MAX_EXAMPLES = 100;
  const MESSAGES = {
    example: "빠른 채우기: 예시를 한 줄 이상 먼저 입력하세요",
    inputs: "빠른 채우기: 입력으로 쓸 이웃 열이 없습니다",
    noRule: "빠른 채우기: 예시에서 규칙을 찾지 못했습니다",
    nothing: "빠른 채우기: 채울 빈 칸이 없습니다",
    changed: "빠른 채우기: 계산하는 동안 시트가 바뀌어 쓰지 않았습니다",
    protectedCell: "보호된 칸은 바꿀 수 없습니다",
  };

  function createSheetFlashFill(deps) {
    const { say, getRange, snapshotDomSheetCells, commitIfEditing, applyCellEdits, engine } = deps;
    const refsApi = host.__EASYOFFICE_SHEET_REFS__;

    const textAt = (map, row, col) => String(map[refsApi.refOf(row, col)]?.value ?? "");

    // 채울 열 옆에서 값이 있는 열을 가까운 쪽부터 모은다. 왼쪽이 없으면 오른쪽을 본다.
    function inputColumns(map, col, top, bottom) {
      const filled = (c) => {
        for (let row = top; row <= bottom; row += 1) if (textAt(map, row, c) !== "") return true;
        return false;
      };
      for (const step of [-1, 1]) {
        const cols = [];
        for (let c = col + step; c >= 1 && cols.length < MAX_INPUT_COLUMNS && filled(c); c += step) cols.push(c);
        if (cols.length > 0) return step < 0 ? cols.reverse() : cols;
      }
      return [];
    }

    // 활성 줄에서 위아래로, 입력 열 중 하나라도 값이 있는 줄까지가 자료 줄이다.
    function dataRows(map, col, row) {
      const neighbours = [col - 1, col + 1].filter((c) => c >= 1);
      const used = (r) => neighbours.some((c) => textAt(map, r, c) !== "");
      let top = row;
      let bottom = row;
      while (top > 1 && used(top - 1)) top -= 1;
      while (used(bottom + 1)) bottom += 1;
      return { top, bottom };
    }

    async function run() {
      commitIfEditing();
      const at = getRange();
      const map = snapshotDomSheetCells();
      const col = at.c1;
      const { top, bottom } = dataRows(map, col, at.r1);
      const cols = inputColumns(map, col, top, bottom);
      if (cols.length === 0) return say(MESSAGES.inputs);
      const examples = [];
      const targets = [];
      for (let row = top; row <= bottom; row += 1) {
        const inputs = cols.map((c) => textAt(map, row, c));
        if (inputs.every((t) => t === "")) continue;
        const own = map[refsApi.refOf(row, col)];
        if (own?.formula) continue;
        if (textAt(map, row, col) !== "") examples.push({ row, inputs, output: textAt(map, row, col) });
        else targets.push({ row, inputs });
      }
      if (examples.length === 0) return say(MESSAGES.example);
      if (targets.length === 0) return say(MESSAGES.nothing);
      const before = engine.stamp();
      let answer;
      try {
        // 예시는 100줄까지 읽는다(엔진의 상한과 같다). 활성 줄에서 가까운 예시부터 본다.
        const nearest = examples.slice().sort((a, b) => Math.abs(a.row - at.r1) - Math.abs(b.row - at.r1)).slice(0, MAX_EXAMPLES);
        answer = await engine.direct({ op: "flashFill", examples: nearest.map(({ inputs, output }) => ({ inputs, output })), rows: targets.map((t) => t.inputs) });
      } catch (err) {
        return say(String(err.message || err));
      }
      // 계산하는 동안 시트가 바뀌었으면 쓰지 않는다.
      if (engine.stamp() !== before) return say(MESSAGES.changed);
      const edits = [];
      answer.values.forEach((value, i) => {
        if (value !== null) edits.push({ ref: refsApi.refOf(targets[i].row, col), value, formula: "" });
      });
      if (edits.length === 0) return say(MESSAGES.noRule);
      const done = await applyCellEdits(edits, "빠른 채우기");
      return say(done ? "빠른 채우기: " + edits.length + "칸" : MESSAGES.protectedCell);
    }

    return { run, actions: { "flash-fill": () => run() } };
  }

  host.__EASYOFFICE_CREATE_SHEET_FLASH_FILL__ = createSheetFlashFill;
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
