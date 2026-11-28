// 이진 최소 힙 기반 프레임 타이머 및 상대 시각 키프레임 시퀀스 스케줄러(PD-304).
// 동일 지연 작업 간 삽입 순서를 보존(FIFO 타이브레이커)하며, `at` 상대 오프셋(`+N`, `-N`, `<`, `<N`)을 풀어 단계를 실행한다.

(function (host) {
  "use strict";

  const TIMER_STOPPED = 0;
  const TIMER_RUNNING = 1;
  const TIMER_IDLE = 2;

  function cmpHeapEntry(a, b) {
    return a.delay !== b.delay ? a.delay < b.delay : a.seq < b.seq;
  }

  /**
   * 이진 최소 힙 기반 프레임 스케줄러. `O(log N)` 삽입·인출과 동일 지연 시 FIFO 실행 순서를 보장한다.
   */
  function createTimer({ now, requestAnimationFrame, cancelAnimationFrame }) {
    const heap = [];
    let state = TIMER_STOPPED;
    let frameId = null;
    let elapsedMs = 0;
    let prevTickMs = 0;
    let nextSeq = 0;
    let runEpoch = 0;

    function siftUp(idx) {
      const entry = heap[idx];
      while (idx > 0) {
        const parent = (idx - 1) >> 1;
        if (!cmpHeapEntry(entry, heap[parent])) break;
        heap[idx] = heap[parent];
        idx = parent;
      }
      heap[idx] = entry;
    }

    function siftDown(idx) {
      const len = heap.length;
      const entry = heap[idx];
      for (;;) {
        const left = (idx << 1) + 1;
        if (left >= len) break;
        const right = left + 1;
        const child = right < len && cmpHeapEntry(heap[right], heap[left]) ? right : left;
        if (!cmpHeapEntry(heap[child], entry)) break;
        heap[idx] = heap[child];
        idx = child;
      }
      heap[idx] = entry;
    }

    function popMin() {
      const top = heap[0];
      const last = heap.pop();
      if (heap.length > 0) {
        heap[0] = last;
        siftDown(0);
      }
      return top;
    }

    function onFrame() {
      frameId = null;
      if (state !== TIMER_RUNNING) return;
      const tickEpoch = runEpoch;
      const ts = now();
      elapsedMs += ts - prevTickMs;
      prevTickMs = ts;

      while (heap.length > 0 && heap[0].delay <= elapsedMs) {
        const job = popMin();
        job.doAction();
        if (state !== TIMER_RUNNING || runEpoch !== tickEpoch) return;
      }
      if (heap.length > 0) {
        frameId = requestAnimationFrame(onFrame);
      } else {
        state = TIMER_IDLE;
      }
    }

    function addAction(action) {
      heap.push({ delay: action.delay, seq: nextSeq++, doAction: action.doAction });
      siftUp(heap.length - 1);
      if (state === TIMER_IDLE) {
        state = TIMER_RUNNING;
        frameId = requestAnimationFrame(onFrame);
      }
    }

    function start() {
      if (frameId !== null) {
        cancelAnimationFrame(frameId);
        frameId = null;
      }
      runEpoch += 1;
      elapsedMs = 0;
      prevTickMs = now();
      state = TIMER_RUNNING;
      frameId = requestAnimationFrame(onFrame);
    }

    function clear() {
      runEpoch += 1;
      state = TIMER_STOPPED;
      if (frameId !== null) {
        cancelAnimationFrame(frameId);
        frameId = null;
      }
      heap.length = 0;
    }

    return { addAction, start, clear };
  }

  /**
   * 키프레임 배치 위치(`at`)를 절대 시각(ms)으로 해석한다.
   * 숫자: 절대 시각, `+N`/`-N`: 직전 단계 끝(`prevEnd`) 기준 오프셋(0 이상 클램프), `<`/`<N`: 직전 단계 시작(`prevStart`) 기준.
   */
  function calcNextTime(prevEnd, atSpec, prevStart) {
    if (typeof atSpec === "number") return atSpec;
    if (typeof atSpec !== "string") return prevEnd;
    if (atSpec === "<") return prevStart;
    if (atSpec.startsWith("<")) return Math.max(0, prevStart + Number.parseFloat(atSpec.slice(1)));
    if (atSpec.startsWith("+") || atSpec.startsWith("-")) return Math.max(0, prevEnd + Number.parseFloat(atSpec));
    return prevEnd;
  }

  /** 단계 `{ at?, duration?, run? }` 목록의 시작 시각과 전체 종료 시각을 계산한다. */
  function resolveSteps(steps) {
    let prevStart = 0;
    let cursor = 0;
    let maxEnd = 0;
    const timed = steps.map((step) => {
      if (step.at !== undefined) {
        cursor = calcNextTime(cursor, step.at, prevStart);
      }
      const start = cursor;
      prevStart = start;
      cursor += step.duration ?? 0;
      maxEnd = Math.max(maxEnd, cursor);
      return { start, run: step.run };
    });
    return { timed, end: maxEnd };
  }

  /**
   * 장면 재생기. `play(steps)`는 장면이 끝나면 `true`로, `clear()`가 끊으면 `false`로 풀린다.
   * 단계의 `run()`이 약속을 돌려주면(애니메이션) 그것도 끝나야 장면이 끝나고, 거절되면 장면이 그 오류로 거절된다.
   */
  function createScenePlayer(timing) {
    let abort = null;

    function play(steps) {
      return new Promise((resolve, reject) => {
        const timer = createTimer(timing);
        const tasks = [];
        const settle = (done, error) => {
          if (abort !== stopScene) return;
          abort = null;
          timer.clear();
          if (error) reject(error);
          else resolve(done);
        };
        const stopScene = () => settle(false);
        abort?.();
        abort = stopScene;
        const { timed, end } = resolveSteps(steps);
        for (const { start, run } of timed) {
          if (!run) continue;
          timer.addAction({
            delay: start,
            doAction: () => {
              const task = new Promise((ok) => ok(run()));
              task.catch((error) => settle(false, error));
              tasks.push(task);
            },
          });
        }
        timer.addAction({ delay: end, doAction: () => Promise.all(tasks).then(() => settle(true), () => {}) });
        timer.start();
      });
    }

    return { play, clear: () => abort?.() };
  }

  host.__EASYOFFICE_COPILOT_TIMELINE__ = Object.freeze({ createTimer, calcNextTime, resolveSteps, createScenePlayer });
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
