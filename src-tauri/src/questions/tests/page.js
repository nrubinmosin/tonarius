// Plays Tonarius to an open question page, inside it, and goes wrong as it may:
// `window.rs` runs this in the real browsers. Gives what did not hold.
(async () => {
  const wrong = [], asked = [], plan = { "/save": [], "/send": [] };
  const pause = (ms) => new Promise((done) => setTimeout(done, ms));
  const check = (what, holds) => { if (!holds) wrong.push(`${what} | ${news()} | ${foot()}`); };
  const until = async (what, holds) => {
    for (let n = 0; n < 300; n += 1) {
      if (holds()) return;
      await pause(20);
    }
    check(`never: ${what}`, false);
  };
  const $ = (id) => document.getElementById(id);
  const news = () => $("news").textContent, foot = () => $("foot").textContent;
  const press = (words) => [...$("news").querySelectorAll("button")].find((it) => it.textContent === words)?.click();
  const type = (at, words) => {
    const area = document.querySelectorAll("textarea")[at];
    area.value = words;
    area.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const wordsIn = (body) => body.answers.map((it) => it.words).join();
  const withAnswers = (from) => asked.slice(from).filter((it) => it.body.answers);

  let there = true, looks = [], stranger = null;
  let now = {
    seq: 1000000, theme: "dark", revision: 50, sent: null, sending: null, said: null, over: null,
    place: { name: "Green house", account: "Claude Code · garden", environment: null, listed: true, up: true, gone: false },
  };
  const reply = (status, value) =>
    new Response(value ? JSON.stringify(value) : "", { status, headers: { "content-type": value ? "application/json" : "text/plain" } });
  const tell = (news) => {
    now = { ...now, ...news, seq: now.seq + 1 };
    looks.splice(0).forEach((look) => look.done(reply(200, now)));
  };
  const leave = () => {
    there = false;
    looks.splice(0).forEach((look) => look.broke(new TypeError("reset")));
  };
  const held = () => {
    let go;
    const until = new Promise((done) => { go = done; });
    return { until, go };
  };
  window.fetch = async (path, { body: text, signal }) => {
    const body = JSON.parse(text);
    asked.push({ path, body });
    if (!there) throw new TypeError("refused");
    if (stranger) return new Response(...stranger);
    if (path === "/look") {
      if (body.seen !== now.seq) return reply(200, now);
      return new Promise((done, broke) => {
        looks.push({ done, broke });
        signal.addEventListener("abort", () => broke(signal.reason));
      });
    }
    let how = plan[path]?.shift();
    if (how?.until) how = await how.until;
    if (how === "stranger") return new Response("{}", { status: 422, headers: { "content-type": "application/json" } });
    if (how === "lost") throw new TypeError("reset");
    if (how) return reply(how, how === 422 ? { why: "this does not fit" } : null);
    const sending = { send: "a1", words: "On their way.", rests: false, may: "takeBack" };
    if (path === "/save" || path === "/send") tell({ revision: now.revision + 1, ...(path === "/send" ? { sending, said: null } : {}) });
    return reply(200, now);
  };

  // One save gets no answer, which ends the look that waits at the true
  // Tonarius. Once one is answered again, all is saved.
  plan["/save"].push("lost");
  type(0, "first");
  await until("it says that nobody answers", () => news().includes("Tonarius does not answer"));
  await until("it is saved after all", () => /saved/.test(foot()) && !news());
  check("the same words", wordsIn(withAnswers(0).at(-1).body) === "first");

  // Tonarius ends. No answers go to whoever is at its port then.
  leave();
  await until("it is noticed with nothing sent", () => news().includes("Tonarius does not answer"));
  const gone = asked.length;
  type(0, "for Tonarius alone");
  document.querySelector("textarea").focus();
  document.querySelector("textarea").blur();
  check("no send is offered", $("send").disabled);
  $("save").click();
  await pause(900);
  check("no answers went out", withAnswers(gone).length === 0 && asked.length > gone);
  check("it says so", news().includes("not saved yet") && foot().startsWith("Not saved"));
  check("the words stay", document.querySelector("textarea").value === "for Tonarius alone");
  there = true;
  await until("it comes back, and they are saved", () => foot().includes("saved ·") && !news());
  check("what was written", wordsIn(withAnswers(gone).at(-1).body) === "for Tonarius alone");

  // Nor to one that answers there with the numbers Tonarius uses, and nothing
  // Tonarius says with them.
  const html = { "content-type": "text/html" }, json = { "content-type": "application/json" };
  const strangers = [
    ["<h1>Gone</h1>", { status: 410, headers: html }],
    ["{}", { status: 410, headers: json }],
    ["<h1>Full</h1>", { status: 507, headers: html }],
    [JSON.stringify({ ...now, seq: now.seq + 1000, over: "no such end" }), { status: 200, headers: json }],
  ];
  for (const [at, one] of strangers.entries()) {
    stranger = one;
    const then = asked.length;
    looks.splice(0).forEach((look) => look.done(new Response(...one)));
    await until(`stranger ${at} is none`, () => news().includes("Tonarius does not answer"));
    type(0, `not for stranger ${at}`);
    $("save").click();
    await pause(600);
    check(`nothing for stranger ${at}`, withAnswers(then).length === 0);
    stranger = null;
    await until(`back from stranger ${at}`, () => foot().includes("saved ·") && !news());
  }
  // The answer to a save, too.
  plan["/save"].push("stranger");
  type(0, "once more");
  await until("that is none either", () => news().includes("Tonarius does not answer"));
  await until("it is saved all the same", () => foot().includes("saved ·") && !news());

  // A press of Send is of what the page shows then.
  const slow = held();
  plan["/save"].push(slow);
  type(0, "at the press");
  await until("a save is under way", () => wordsIn(withAnswers(0).at(-1).body) === "at the press");
  $("send").click();
  type(0, "after the press");
  tell({ place: { ...now.place, name: "Orchard", account: "Codex · garden" } });
  await until("the new name", () => $("chat").textContent === "Orchard");
  slow.go();
  await until("it is sent", () => asked.some((it) => it.path === "/send"));
  const sent = asked.find((it) => it.path === "/send").body;
  check("the words of the press", wordsIn(sent) === "at the press");
  check("the place of the press", sent.name === "Green house" && sent.account === "Claude Code · garden");
  await until("the rest is saved after it", () => wordsIn(withAnswers(0).at(-1).body) === "after the press");

  // A word is about the send it was shown with.
  press("Take back");
  check("the send is named", asked.at(-1).path === "/take-back" && asked.at(-1).body.send === "a1");
  tell({ sending: null, said: { how: "takenBack" } });
  await until("taken back", () => news().includes("Taken back"));

  // An alert that was closed stays closed, whatever is saved next.
  $("news").querySelector(".close")?.click();
  check("it is closed", !news());
  type(0, "more");
  await until("more is saved", () => wordsIn(withAnswers(0).at(-1).body) === "more" && foot().includes("saved ·"));
  check("it stays closed", !news());

  // A send that failed with its save is not forgotten once that is made good.
  plan["/send"].push(507);
  plan["/save"].push(507);
  type(0, "with a full drive");
  $("send").click();
  await until("the drive is full", () => news().includes("could not write them to the drive"));
  await until("it was not sent", () => news().includes("Your answers were not sent") && foot().includes("saved ·"));
  press("Send again");
  await until("it is on its way", () => news().includes("On their way."));
  check("nothing else is said", !news().includes("were not sent"));
  tell({ sending: null, said: null, sent: { revision: now.revision, count: 1, items: 3 } });
  await until("it was sent", () => foot().endsWith("· sent"));

  // One whose answer alone got lost is on its way, and is not said to have failed.
  const lost = held();
  plan["/send"].push(lost);
  type(0, "answer lost");
  $("send").click();
  await until("it went", () => asked.at(-1).path === "/send");
  now = { ...now, seq: now.seq + 1, revision: now.revision + 1, sending: { send: "b2", words: "It waits.", rests: false, may: null } };
  lost.go("lost");
  await until("it is seen", () => news().includes("It waits."));
  tell({ sending: null, said: { how: "not", why: "It was refused." } });
  await until("its own end is told", () => news().includes("It was refused."));
  check("and no other", !news().includes("were not sent"));

  // Shortened while a send is refused as too large, it is saved by itself.
  const large = held();
  plan["/send"].push(large);
  type(0, "far too long");
  $("send").click();
  await until("it went", () => asked.at(-1).path === "/send" && wordsIn(asked.at(-1).body) === "far too long");
  type(0, "short");
  await pause(600);
  large.go(413);
  await until("the short one is saved", () => wordsIn(withAnswers(0).at(-1).body) === "short" && foot().includes("saved ·"));
  await until("that it was not sent is said", () => news().includes("Your answers were not sent"));

  // Where they go, before anything is pressed.
  tell({ place: { ...now.place, up: false } });
  await until("it is not connected", () => $("goes").textContent.startsWith("Not connected now"));
  tell({ place: { ...now.place, listed: null, name: "" } });
  await until("the list does not read", () => $("chat").textContent === "cannot be read now");
  check("that is no chat that is gone", !news().includes("not in the list"));

  // Given up by the person, and not by Tonarius yet.
  tell({ place: { ...now.place, listed: true, name: "Green house" } });
  tell({ sending: { send: "c3", words: "Still giving up.", rests: false, may: null, ended: "not" } });
  await until("it is not said to be going", () => news().includes("Your answers were not sent") && !news().includes("Sending"));
  tell({ sending: null, said: null });

  // The page ends while a send has no answer.
  const late = held();
  plan["/send"].push(late);
  type(0, "at the very end");
  $("send").click();
  await until("the last one went", () => asked.at(-1).path === "/send");
  tell({ over: "closed" });
  await until("it may not be sent", () => news().includes("Tonarius was closed") && news().includes("may not have been sent"));
  late.go("lost");
  await pause(100);
  check("that stays", news().includes("may not have been sent") && news().includes("NOT saved"));
  return wrong;
})()
