// EasyOffice 코파일럿 스레드 내 답변 평가(좋아요/싫어요) 및 싫어요 사유 상태 관리 (PD-388, PD-475).
// 평가는 로컬 대화 메시지 객체에만 보관하며 외부로 전송하지 않고, 다음 요청 프롬프트 끝 한 줄 힌트로만 반영한다.

(function (host) {
  "use strict";

  const RATINGS = Object.freeze(["up", "down"]);
  const VALID_RATINGS = new Set(RATINGS);

  const FEEDBACK_TAGS = Object.freeze([
    Object.freeze({ key: "inaccurate", label: "부정확함", rating: "down", icon: "circle-alert" }),
    Object.freeze({ key: "too_long", label: "너무 김", rating: "down", icon: "pen-tool" }),
    Object.freeze({ key: "not_matched", label: "지시와 다름", rating: "down", icon: "circle-alert" }),
    Object.freeze({ key: "other", label: "기타", rating: "down", icon: "circle-help" }),
  ]);

  const TAG_INDEX = new Map(FEEDBACK_TAGS.map((entry) => [entry.key, entry]));

  function getTagsForRating(rating) {
    if (!VALID_RATINGS.has(rating)) return [];
    return FEEDBACK_TAGS.filter((entry) => entry.rating === rating);
  }

  function getTagByKey(key) {
    return TAG_INDEX.get(key);
  }

  /** 같은 평가를 다시 누르면 해제하고, 다른 평가로 바꾸면 기존 사유를 초기화한다. */
  function rate(msg, rating) {
    if (!VALID_RATINGS.has(rating)) return;
    msg.feedback = msg.feedback === rating ? null : rating;
    msg.feedbackTag = "";
  }

  /** 현재 평가 유형과 일치하는 사유 키만 허용하며, 같은 키를 다시 누르면 해제한다. */
  function pickTag(msg, key) {
    const tag = TAG_INDEX.get(key);
    if (!tag || tag.rating !== msg.feedback) return;
    msg.feedbackTag = msg.feedbackTag === key ? "" : key;
  }

  /** 다음 질문 끝에 덧붙이는 한 줄 평가 메모를 생성한다. */
  function feedbackNote(answer) {
    if (!answer) return "";
    if (answer.feedback === "up") return "[직전 답변 평가: 좋아요 - 이 방식 유지]";
    if (answer.feedback !== "down") return "";
    const tag = TAG_INDEX.get(answer.feedbackTag);
    return tag
      ? `[직전 답변 평가: 싫어요 - ${tag.label}]`
      : "[직전 답변 평가: 싫어요]";
  }

  host.__EASYOFFICE_COPILOT_FEEDBACK__ = {
    RATINGS,
    FEEDBACK_TAGS,
    getTagsForRating,
    getTagByKey,
    rate,
    pickTag,
    feedbackNote,
  };
})(globalThis.__EASYOFFICE_HOST_ENV__ || globalThis);
