import { FormEvent, useCallback, useEffect, useRef, useState } from "react";
import {
  applyFix, fileItem, trashDownload, fileName, findProblems, gb, OrganizeItem, Problem, scanDownloads, scanForViruses, Status, SpaceView,
  storageReport, systemStatus, trashItems, undoLast, undoEntry, history, Entry, Activity, activityLog, undoPipToday, Autonomy, getAutonomy, Offer, autonomyOffers, answerOffer, TidyView, tidyToday, checkTidyNow, approveTidy, setInstallersAuto, setAutonomyLevel, pausePip, Level, DigestSettings, getDigestSettings,
  setDigestSettings, sendDigestNow, askPip, localAiAvailable, Memory, getMemory, setName, addFact, updateFact, deleteFact,
  resetMemory, importOldMemory, Undone, Proposal, Rule, RuleKind, listRules, saveRule, deleteRule, declineRule, scanDownload,
  DiskDay, diskHistory, CareReport, careReport, getAutostart, setAutostart, setBackgroundSettings, onDownloadsChanged,
  AutopilotFiled, AutopilotStatus, autopilotStatus, onAutopilot, setAutopilotPaused, setRuleAuto,
  PlanView, makePlan, runPlan, undoPlan, cancelPlan, pipContext, PipWindow, getPipWindow, setPipWindow, onPipWindowChanged, showPipNow,
} from "./api";
import { allSteps } from "./plan";
import { ruleLabel } from "./insights";
import { PlanAsk, PlanPanel } from "./planPanel";
import { clearOldMemory, fromModel, Job, readOldMemory, understand } from "./brain";
import { Choice, initialChoice, withoutTrashed } from "./cleanup";
import { HistoryPanel, MemoryPanel, SpacePanel } from "./panels";
import { ActivityPanel } from "./activityPanel";
import { AutonomyPanel } from "./autonomyPanel";
import { TidyPanel } from "./tidyPanel";
import { AutopilotPanel, DownloadsPanel, RulesPanel } from "./filing";
import { BackgroundPanel, DesktopPipOffer, DesktopPipPanel, shouldOfferDesktopPip, StorageHistoryPanel } from "./settings";
import { CarePanel } from "./carePanel";
import { friendlyAppName } from "./appName";
import { Mood, PipStage } from "./pip/Pip";
import { Graphics, useSavingPower } from "./pip/power";
import { calmer, direct, initialDirector, loadPipSettings, PipSettings, savePipSettings, tick } from "./pip/director";
import { onTaskMessage, TaskMessage } from "./pip/taskEvents";
import { advance, emptyVis, nextChange, phase, receive, Vis } from "./pip/visualizer";
import { gestureAt } from "./pip/gestures";
import { TaskBoard } from "./pip/TaskBoard";
import "./App.css";

type ChatLine = { from: "pip" | "me"; text: string };

const JOBS: { id: Job; label: string; ready: boolean }[] = [
  { id: "files", label: "Tidy my downloads", ready: true },
  { id: "speed", label: "Check my computer", ready: true },
  { id: "storage", label: "Free up space", ready: true },
  { id: "fixes", label: "Fix problems", ready: true },
  { id: "scan", label: "Scan for viruses", ready: true },
];

export default function App() {
  const [memory, setMemory] = useState<Memory>({ name: null, facts: [], stored_in: null });
  const [mood, setMood] = useState<Mood>("idle");
  // Pip's body language for real tasks comes from the engine's events, not from here.
  const [director, setDirector] = useState(initialDirector);
  const [pipSettings, setPipSettings] = useState<PipSettings>(loadPipSettings);
  const savingPower = useSavingPower(pipSettings.graphics);
  const settingsRef = useRef(pipSettings);
  settingsRef.current = pipSettings;
  const [speech, setSpeech] = useState("Hi! I'm Pip. I keep your computer tidy, fast and safe.");
  const [suggestions, setSuggestions] = useState<OrganizeItem[]>([]);
  const [status, setStatus] = useState<Status | null>(null);
  const [space, setSpace] = useState<SpaceView | null>(null);
  const [choice, setChoice] = useState<Choice>({ keep: {}, trash: new Set() });
  const [entries, setEntries] = useState<Entry[]>([]);
  const [diary, setDiary] = useState<Activity[]>([]);
  const [autonomy, setAutonomy] = useState<Autonomy | null>(null);
  const [offers, setOffers] = useState<Offer[]>([]);
  const [tidy, setTidy] = useState<TidyView | null>(null);
  const [problems, setProblems] = useState<Problem[] | null>(null);
  const [chat, setChat] = useState<ChatLine[]>([]);
  const [draft, setDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const happyTimer = useRef<number | undefined>(undefined);

  const [digest, setDigest] = useState<DigestSettings | null>(null);
  const [localAi, setLocalAi] = useState(false);
  const [thinking, setThinking] = useState(false);
  const [rules, setRules] = useState<Rule[]>([]);
  const [autopilot, setAutopilot] = useState<AutopilotStatus>({ paused: false, left_today: 0, daily_limit: 50, waiting: [], watching: true });
  const [autoFiled, setAutoFiled] = useState<AutopilotFiled[]>([]);
  const [proposal, setProposal] = useState<Proposal | null>(null);
  const [diskDays, setDiskDays] = useState<DiskDay[]>([]);
  const [care, setCare] = useState<CareReport | null>(null);
  const loadCare = () => careReport().then(setCare).catch(() => {});
  const [autostart, setAutostartState] = useState<boolean | null>(null);
  const [pipWin, setPipWin] = useState<PipWindow | null>(null);
  const [offerPip, setOfferPip] = useState(false);
  const [plan, setPlan] = useState<PlanView | null>(null);
  const [chosenSteps, setChosenSteps] = useState<Set<number>>(new Set());
  const [lastPlanBatch, setLastPlanBatch] = useState<number | null>(null);
  const showingDownloads = useRef(false);
  // While a plan is open, its file IDs must stay valid, so new downloads don't trigger a rescan.
  showingDownloads.current = suggestions.length > 0 && !plan;

  // The task visualizer replays confirmed results as cards; it holds "done"
  // messages back from the director until the replay catches up.
  const visRef = useRef<Vis>(emptyVis);
  const [vis, setVis] = useState<Vis>(emptyVis);
  const toDirector = (ms: TaskMessage[]) => {
    for (const m of ms) setDirector((d) => direct(d, m, settingsRef.current, Date.now()));
  };
  const gesture = useCallback(() => {
    const v = visRef.current;
    return v.playing ? gestureAt(v.playing.motion, phase(v, Date.now())) : null;
  }, []);

  useEffect(() => {
    let stop: (() => void) | undefined;
    let gone = false;
    onTaskMessage((m) => {
      const r = receive(visRef.current, m, Date.now(), settingsRef.current.reducedMotion);
      visRef.current = r.vis;
      setVis(r.vis);
      toDirector(r.pass);
    }).then((f) => (gone ? f() : (stop = f)));
    return () => {
      gone = true;
      stop?.();
    };
  }, []);

  // Short poses (celebrate, a small "oh no", an alert) end on their own.
  useEffect(() => {
    if (director.until === null) return;
    const t = window.setTimeout(() => setDirector((d) => tick(d, Date.now())), Math.max(0, director.until - Date.now()) + 20);
    return () => window.clearTimeout(t);
  }, [director.until]);

  const visNext = nextChange(vis);
  useEffect(() => {
    if (visNext === null) return;
    let t: number | undefined;
    const run = () => {
      const r = advance(visRef.current, Date.now());
      visRef.current = r.vis;
      setVis(r.vis);
      toDirector(r.pass);
      // A timer that fires a little early tries again rather than stalling.
      if (nextChange(r.vis) === visNext) t = window.setTimeout(run, 20);
    };
    t = window.setTimeout(run, Math.max(0, visNext - Date.now()) + 10);
    return () => window.clearTimeout(t);
  }, [visNext]);

  function changePipSettings(next: PipSettings) {
    setPipSettings(next);
    savePipSettings(next);
  }

  // While the engine is working on a task, its pose wins over chat moods.
  const shownMood: Mood = director.pose !== "idle" ? calmer(director.pose, pipSettings) : mood;

  useEffect(() => {
    listRules().then(setRules).catch(() => {});
    diskHistory().then(setDiskDays).catch(() => {});
    loadCare();
    getAutostart().then(setAutostartState).catch(() => setAutostartState(null));
    getPipWindow()
      .then((p) => {
        setPipWin(p);
        setOfferPip(shouldOfferDesktopPip(p));
      })
      .catch(() => {});
    let stopPip: (() => void) | undefined;
    let stop: (() => void) | undefined;
    let gone = false;
    onDownloadsChanged((n) => {
      if (showingDownloads.current) scanDownloads().then(setSuggestions).catch(() => {});
      else say(`I noticed ${n === 1 ? "a new download" : `${n} new downloads`}. Tap "Tidy my downloads" to see where they'd go.`);
    }).then((f) => (gone ? f() : (stop = f)));
    onPipWindowChanged(setPipWin).then((f) => (gone ? f() : (stopPip = f)));
    autopilotStatus().then(setAutopilot).catch(() => {});
    let stopAuto: (() => void) | undefined;
    onAutopilot(
      (f) => {
        setAutoFiled((xs) => [f, ...xs.filter((x) => x.batch !== f.batch)].slice(0, 5));
        say(`I filed ${f.file_name} into ${f.destination} by your automatic rule. You can undo it under Autopilot.`, "happy");
        autopilotStatus().then(setAutopilot).catch(() => {});
        refreshHistory();
      },
      () => {
        autopilotStatus().then(setAutopilot).catch(() => {});
        say("A new download matches one of your automatic rules. I'll file it in a minute. You can pause me under Autopilot.");
      },
    ).then((f) => (gone ? f() : (stopAuto = f)));
    return () => {
      gone = true;
      stop?.();
      stopPip?.();
      stopAuto?.();
    };
  }, []);

  useEffect(() => {
    getDigestSettings().then(setDigest).catch(() => setDigest(null));
    localAiAvailable().then(setLocalAi).catch(() => setLocalAi(false));
    refreshHistory();
    // Move memory that older versions kept in the window into the database, once.
    const old = readOldMemory();
    const load = old ? importOldMemory(old.name, old.facts).then((m) => (clearOldMemory(), m)) : getMemory();
    Promise.all([load.catch(() => null), pipContext().catch(() => ({ lines: [] as string[] }))]).then(([m, ctx]) => {
      if (m) setMemory(m);
      const hello = m?.name ? `Welcome back, ${m.name}!` : "Hi! I'm Pip.";
      const news = ctx.lines.slice(0, 2).join(" ");
      if (m?.name || news) setSpeech(news ? `${hello} ${news}` : `${hello} What should we do?`);
    });
  }, []);

  function refreshHistory() {
    history().then(setEntries).catch(() => {});
    activityLog().then(setDiary).catch(() => {});
    getAutonomy().then(setAutonomy).catch(() => {});
    autonomyOffers().then(setOffers).catch(() => {});
    tidyToday().then(setTidy).catch(() => {});
  }

  async function tidyAction(work: () => Promise<string>) {
    setBusy(true);
    try {
      say(await work());
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
      refreshHistory();
    }
  }

  const approveToday = () =>
    tidyAction(async () => {
      const r = await approveTidy();
      return r.moved === 0
        ? "Nothing needed moving after all."
        : `Done. ${r.moved} file${r.moved === 1 ? "" : "s"} went to the Trash${r.skipped ? `, ${r.skipped} had changed so I left them` : ""}. Undo is in Pip's diary.`;
    });
  const checkTidy = () =>
    tidyAction(async () => {
      const v = await checkTidyNow();
      setTidy(v);
      return v.words ? `I found ${v.words}.` : "Nothing to tidy right now.";
    });
  const answerInstallers = (yes: boolean) =>
    tidyAction(async () => {
      setTidy(await setInstallersAuto(yes));
      return yes ? "Okay. I'll move old installers to the Trash on my own, and tell you each time." : "Okay, I'll ask first.";
    });

  async function answer(o: Offer, yes: boolean) {
    setBusy(true);
    try {
      setOffers(await answerOffer(o, yes));
      if (!yes) say("Okay, I'll keep asking you.");
      else if (o.kind === "try_out") say("Great. For a week I'll only write down what I would have done, then show you.");
      else say("Thanks. I'll file those on my own now, and you can undo any of it.");
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
      refreshHistory();
      listRules().then(setRules).catch(() => {});
    }
  }

  async function changeLevel(l: Level) {
    try {
      await setAutonomyLevel(l);
      say(l === "hands_on" ? "Okay, I'll ask before doing anything." : l === "helper" ? "Okay, I'll only do the jobs you switched on." : "Okay. I'll do the jobs you switched on, and offer to help with more sooner.");
    } catch (e) {
      say(String(e));
    } finally {
      refreshHistory();
      autopilotStatus().then(setAutopilot).catch(() => {});
    }
  }

  async function pauseOrResume(minutes: number, resume = false) {
    try {
      await pausePip(minutes, resume);
      say(resume ? "Back to work." : "Paused. I won't change anything on my own until then.");
    } catch (e) {
      say(String(e));
    } finally {
      refreshHistory();
      autopilotStatus().then(setAutopilot).catch(() => {});
    }
  }

  async function undoDiary(a: Activity) {
    if (a.batch === null) return;
    setBusy(true);
    try {
      const r = await undoPlan(a.batch);
      say(r.failed.length ? `I couldn't put everything back: ${r.failed[0][1]}` : "Done, that's back where it was.");
    } catch (e) {
      say(`I couldn't undo that: ${String(e)}`);
    } finally {
      setBusy(false);
      refreshHistory();
    }
  }

  async function undoToday() {
    setBusy(true);
    try {
      const r = await undoPipToday();
      say(r.failed.length ? `I put back ${r.undone}, but ${r.failed.length} couldn't move: ${r.failed[0][1]}` : `Done. I put back all ${r.undone} things I did on my own today.`);
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
      refreshHistory();
    }
  }

  async function changeMemory(change: Promise<Memory>) {
    try {
      setMemory(await change);
    } catch (e) {
      say(String(e));
    }
  }
  useEffect(() => () => window.clearTimeout(happyTimer.current), []);

  function say(text: string, next: Mood = "talk") {
    setSpeech(text);
    setMood(next);
    window.clearTimeout(happyTimer.current);
    happyTimer.current = window.setTimeout(() => setMood("idle"), next === "happy" ? 2500 : 1800);
  }

  async function runJob(job: Job) {
    const def = JOBS.find((j) => j.id === job)!;
    if (!def.ready) return say(`"${def.label}" is coming in the next version. I'm learning it now!`);
    setBusy(true);
    setMood("work");
    try {
      if (job === "files") {
        setSpeech("Let me peek in your Downloads…");
        const found = await scanDownloads();
        setSuggestions(found);
        const secret = found.filter((s) => s.sensitive).length;
        say(
          found.length === 0
            ? "Your Downloads folder is already tidy!"
            : `I found ${found.length} files and know where each one goes.` +
                (secret ? ` ${secret} look private, so please check where they should go.` : "") +
                " Approve the ones you like.",
        );
      } else if (job === "speed") {
        setSpeech("Checking how your computer is doing…");
        const s = await systemStatus();
        setStatus(s);
        diskHistory().then(setDiskDays).catch(() => {});
        const disk = s.disks[0];
        say(
          `Health score ${s.health_score}. ` +
            (disk ? `${disk.free_gb} GB free on ${disk.name || "your main disk"}. ` : "") +
            `Memory is ${Math.round(s.memory_used_pct)}% used` +
            (s.top_apps[0] ? `, mostly by ${friendlyAppName(s.top_apps[0].name)}.` : "."),
        );
      } else if (job === "storage") {
        setSpeech("Let me see what's taking up your space…");
        const r = await storageReport();
        setSpace(r);
        setChoice(initialChoice(r));
        const total = r.duplicate_bytes + r.installer_bytes;
        say(
          total > 0
            ? `I found ${gb(total)} of duplicates and old installers. Anything you remove goes to the Trash, so you can get it back. The space comes back when you empty the Trash.`
            : "No duplicates or old installers. I listed your biggest files in case you want to look.",
        );
      } else if (job === "fixes") {
        setSpeech("Reading how your computer is doing…");
        const p = await findProblems();
        setProblems(p);
        say(p.length ? `I found ${p.length} thing${p.length > 1 ? "s" : ""} to look at. I'll ask before fixing anything.` : "No problems found. Your computer looks healthy!", p.length ? "talk" : "happy");
      } else if (job === "scan") {
        setSpeech("Scanning the files you downloaded this week…");
        const r = await scanForViruses();
        if (r.result === "clean") say(`All clean! ${r.engine} checked ${r.files} recent download${r.files === 1 ? "" : "s"}.`, "happy");
        else if (r.result === "threats") say(`${r.engine} flagged ${r.found.map(fileName).join(", ")}. Don't open ${r.found.length > 1 ? "them" : "it"}. Your antivirus can quarantine it.`);
        else if (r.result === "no_engine") say(r.hint);
        else say(`The scan didn't finish: ${r.message}`);
      }
    } catch (e) {
      say(`Oops, something went wrong: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  async function approve(s: OrganizeItem, folder?: string) {
    setMood("work");
    try {
      const done = await fileItem(s.id, folder);
      setSuggestions((list) => list.filter((x) => x.id !== s.id));
      setProposal(done.proposal);
      say(`Filed ${s.file_name}${folder ? ` in ${folder}` : ` in ${s.destination}`}.`);
    } catch (e) {
      say(`I couldn't move that one: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function trashInstaller(s: OrganizeItem) {
    setMood("work");
    try {
      await trashDownload(s.id);
      setSuggestions((list) => list.filter((x) => x.id !== s.id));
      say(`Moved ${s.file_name} to the Trash. It stays there if you need it back.`);
    } catch (e) {
      say(`I couldn't move that one: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function askForPlan(goal: string, useAi: boolean) {
    setBusy(true);
    setMood("work");
    setSpeech(useAi ? "Thinking about a plan…" : "Putting a plan together…");
    try {
      const v = await makePlan(goal, useAi);
      setPlan(v);
      setSuggestions(v.items);
      setChosenSteps(allSteps(v.plan));
      const n = v.plan.steps.length;
      say(n ? `Here's my plan: ${n} step${n === 1 ? "" : "s"}. Untick anything you don't want, then press Do.` : "There's nothing in Downloads for a plan.");
    } catch (e) {
      say(`I couldn't make a plan: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  async function doPlan() {
    if (!plan) return;
    setBusy(true);
    setMood("work");
    try {
      const ids = plan.plan.steps.filter((s) => chosenSteps.has(s.item_id)).map((s) => s.item_id);
      const r = await runPlan(ids);
      setPlan(null);
      setLastPlanBatch(r.filed > 0 ? r.batch : null);
      setSuggestions(await scanDownloads());
      const failed = r.failed.length ? ` ${r.failed.length} didn't move: ${r.failed.map(([n, why]) => `${n} (${why})`).join(", ")}.` : "";
      say(`Done: I filed ${r.filed} file${r.filed === 1 ? "" : "s"}.${failed} You can undo the whole plan.`);
    } catch (e) {
      say(`The plan didn't run: ${String(e)}`);
    } finally {
      setBusy(false);
      refreshHistory();
    }
  }

  async function undoWholePlan() {
    if (lastPlanBatch === null) return;
    try {
      const r = await undoPlan(lastPlanBatch);
      setLastPlanBatch(null);
      setSuggestions(await scanDownloads());
      const failed = r.failed.length ? ` ${r.failed.length} couldn't go back: ${r.failed.map(([n, why]) => `${n} (${why})`).join(", ")}.` : "";
      say(`I put back ${r.undone} file${r.undone === 1 ? "" : "s"}.${failed}`);
    } catch (e) {
      say(`I couldn't undo the plan: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function checkDownload(s: OrganizeItem) {
    setBusy(true);
    setMood("work");
    setSpeech(`Asking your antivirus about ${s.file_name}…`);
    try {
      const r = await scanDownload(s.id);
      if (r.result === "clean")
        say(`${r.engine} found nothing in ${s.file_name}. The warning signs are still worth a thought: only open it if you trust where it came from.`);
      else if (r.result === "threats") say(`${r.engine} flagged ${s.file_name} as a threat. Don't open it. Your antivirus can quarantine it.`);
      else if (r.result === "no_engine") say(r.hint);
      else say(`The check didn't finish: ${r.message}`);
    } catch (e) {
      say(`I couldn't check it: ${String(e)}`);
    } finally {
      setBusy(false);
    }
  }

  async function acceptProposal(p: Proposal) {
    try {
      setRules(await saveRule(p.kind, p.value, p.folder));
      setProposal(null);
      say(`Got it. From now on I'll suggest Documents/${p.folder} for those. You can change it under Your filing rules, or tick "Let Pip do this automatically" there to have me file them on my own.`, "happy");
    } catch (e) {
      say(String(e));
    }
  }

  async function declineProposal(p: Proposal) {
    setProposal(null);
    try {
      await declineRule(p);
    } catch {
      /* the offer may come back; nothing else changes */
    }
  }

  async function addRule(kind: RuleKind, value: string, folder: string): Promise<boolean> {
    try {
      setRules(await saveRule(kind, value, folder));
      return true;
    } catch (e) {
      say(String(e));
      return false;
    }
  }

  // Count down while downloads wait for Autopilot.
  useEffect(() => {
    if (autopilot.waiting.length === 0) return;
    const t = setTimeout(() => autopilotStatus().then(setAutopilot).catch(() => {}), 3000);
    return () => clearTimeout(t);
  }, [autopilot]);

  async function changeRuleAuto(id: number, auto: boolean) {
    try {
      setRules(await setRuleAuto(id, auto));
      setAutopilot(await autopilotStatus());
      const r = rules.find((x) => x.id === id);
      if (auto && r) say(`OK. From now on I'll file new ${ruleLabel(r.kind, r.value).toLowerCase()} into Documents/${r.folder} on my own, a minute after they download. You can undo any of them.`, "happy");
    } catch (e) {
      say(String(e));
    }
  }

  async function pauseAutopilot(paused: boolean) {
    try {
      await setAutopilotPaused(paused);
      setAutopilot(await autopilotStatus());
      refreshHistory();
    } catch (e) {
      say(String(e));
    }
  }

  async function undoAutoFiled(f: AutopilotFiled) {
    setBusy(true);
    try {
      const r = await undoPlan(f.batch);
      setAutoFiled((xs) => xs.filter((x) => x.batch !== f.batch));
      say(r.failed.length ? `I couldn't put ${f.file_name} back: ${r.failed[0][1]}` : `Done: ${f.file_name} is back in Downloads.`);
      refreshHistory();
    } catch (e) {
      say(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function removeRule(id: number) {
    try {
      setRules(await deleteRule(id));
    } catch (e) {
      say(String(e));
    }
  }

  async function changeBackground(next: DigestSettings) {
    try {
      setDigest(await setBackgroundSettings(next));
    } catch (e) {
      say(String(e));
    }
  }

  async function changeAutostart(on: boolean) {
    try {
      setAutostartState(await setAutostart(on));
    } catch (e) {
      say(`I couldn't change that: ${String(e)}`);
    }
  }

  async function cleanUp() {
    if (!space || choice.trash.size === 0) return;
    setBusy(true);
    setMood("work");
    try {
      const ids = [...choice.trash];
      const out = await trashItems(ids);
      const view = withoutTrashed(space, new Set(ids));
      setSpace(view);
      setChoice(initialChoice(view));
      const skipped = out.skipped.length ? ` I left ${out.skipped.length} alone: ${out.skipped.map(([n, why]) => `${n} (${why})`).join(", ")}.` : "";
      say(
        out.moved > 0
          ? `I moved ${out.moved} file${out.moved === 1 ? "" : "s"} (${gb(out.moved_bytes)}) to the Trash. Empty the Trash to get that space back.${skipped}`
          : `Nothing was moved.${skipped}`,
      );
      if (out.skipped.length) setSpace(await storageReport().then((v) => (setChoice(initialChoice(v)), v)));
    } catch (e) {
      say(`I couldn't clean up: ${String(e)}`);
    } finally {
      setBusy(false);
      refreshHistory();
    }
  }

  function explainUndo(u: Undone | null) {
    if (!u) return say("There's nothing to undo yet.");
    if (u.how_to) return say(u.how_to);
    say("Done, I put it back where it was.", "happy");
  }

  async function undoOne(e: Entry) {
    try {
      explainUndo(await undoEntry(e.id));
    } catch (err) {
      say(`I couldn't undo that: ${String(err)}`);
    } finally {
      refreshHistory();
    }
  }

  async function fix(p: Problem) {
    if (!p.fix) return;
    if (p.fix === "free_space") return runJob("storage");
    setMood("work");
    try {
      const freed = await applyFix(p.fix);
      setProblems((list) => (list ?? []).filter((x) => x.id !== p.id));
      say(`Done! I moved ${gb(freed)} of old temporary files to the Trash. Empty the Trash to get the space back.`, "happy");
    } catch (e) {
      say(`That fix didn't work: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function updateDigest(enabled: boolean, time: string) {
    try {
      setDigest(await setDigestSettings(enabled, time));
    } catch (e) {
      say(String(e));
    }
  }

  async function previewDigest() {
    try {
      const d = await sendDigestNow();
      say(`Sent! It says: "${d.title}. ${d.body}"`, "happy");
    } catch (e) {
      say(`I couldn't send it: ${String(e)}`);
    }
  }

  async function undo() {
    try {
      explainUndo(await undoLast());
    } catch (e) {
      say(`I couldn't undo that: ${String(e)}`);
    } finally {
      refreshHistory();
    }
  }

  async function send(e: FormEvent) {
    e.preventDefault();
    const text = draft.trim();
    if (!text || thinking) return;
    setDraft("");
    setChat((c) => [...c, { from: "me", text }]);
    let intent = understand(text);
    let usedModel = false;
    if (localAi) {
      setThinking(true);
      setMood("talk");
      setSpeech("Hmm, let me think…");
      try {
        const answer = await askPip(text);
        if (answer) {
          usedModel = true;
          intent = fromModel(answer);
          // The backend already checked and stored anything the model learned.
          if (answer.kind === "learn" || answer.kind === "name") getMemory().then(setMemory).catch(() => {});
        }
      } catch {
        /* keep the rules' answer */
      } finally {
        setThinking(false);
      }
    }
    setChat((c) => [...c, { from: "pip", text: intent.reply }]);
    if (!usedModel && intent.kind === "name") changeMemory(setName(intent.name));
    if (!usedModel && intent.kind === "learn") changeMemory(addFact(intent.fact));
    say(intent.reply);
    if (intent.kind === "job") runJob(intent.job);
  }

  return (
    <div className="app">
      <header className="top">
        <h1>
          Tidyelp <span>with Pip</span>
        </h1>
        <label className="quality">
          Graphics
          <select value={pipSettings.graphics} onChange={(e) => changePipSettings({ ...pipSettings, graphics: e.target.value as Graphics })}>
            <option value="auto">Automatic (saves battery when low)</option>
            <option value="hd">High definition</option>
            <option value="low">Battery saver</option>
          </select>
        </label>
        <label className="quality">
          <input
            type="checkbox"
            checked={pipSettings.reducedMotion}
            onChange={(e) => changePipSettings({ ...pipSettings, reducedMotion: e.target.checked })}
          />
          Calm motion
        </label>
      </header>

      <main className="layout">
        <section className="stage" aria-label="Pip">
          <p className="bubble" aria-live="polite">
            {speech}
          </p>
          <div className="canvas" aria-hidden="true">
            <PipStage mood={shownMood} quality={savingPower ? "low" : "hd"} lowPower={savingPower} reducedMotion={pipSettings.reducedMotion || savingPower} gesture={gesture} desk={{ vis, now: () => visRef.current }} />
          </div>
          <TaskBoard vis={vis} />
        </section>

        <aside className="side">
          {offerPip && pipWin && (
            <DesktopPipOffer
              onAnswer={(yes) => {
                setOfferPip(false);
                if (yes) setPipWindow({ ...pipWin, enabled: true }).then(setPipWin).catch((e) => say(String(e)));
              }}
            />
          )}
          <div className="card">
            <h2>Ask Pip to</h2>
            <div className="jobs">
              {JOBS.map((j) => (
                <button key={j.id} type="button" disabled={busy} onClick={() => runJob(j.id)} className={j.ready ? "" : "soon"}>
                  {j.label}
                  {!j.ready && <small>soon</small>}
                </button>
              ))}
            </div>
          </div>

          <PlanAsk localAi={localAi} busy={busy} onAsk={askForPlan} />

          {plan && (
            <PlanPanel view={plan} chosen={chosenSteps} setChosen={setChosenSteps} onRun={doPlan} onCancel={() => {
              setPlan(null);
              cancelPlan().catch(() => {});
            }} busy={busy} />
          )}

          {lastPlanBatch !== null && (
            <div className="card">
              <h2>Plan done</h2>
              <button type="button" className="primary" onClick={undoWholePlan}>
                Undo the whole plan
              </button>
            </div>
          )}

          <DownloadsPanel
            items={suggestions}
            onApprove={approve}
            onTrash={trashInstaller}
            onCheck={checkDownload}
            onUndo={undo}
            proposal={proposal}
            onAccept={acceptProposal}
            onDecline={declineProposal}
            busy={busy}
          />

          {space && <SpacePanel view={space} choice={choice} setChoice={setChoice} onTrash={cleanUp} busy={busy} />}

          {problems && problems.length > 0 && (
            <div className="card">
              <h2>Problems Pip found</h2>
              <ul className="list">
                {problems.map((p) => (
                  <li key={p.id}>
                    <div>
                      <strong>{p.title}</strong>
                      <span>{p.why}</span>
                    </div>
                    {p.fix && (
                      <button type="button" onClick={() => fix(p)}>
                        {p.fix === "free_space" ? "Show me" : "Fix it"}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            </div>
          )}

          {status && (
            <div className="card">
              <h2>Computer health</h2>
              <p className="score">{status.health_score}</p>
              <ul className="facts">
                {status.disks.map((d) => (
                  <li key={d.mount}>
                    {d.mount}: {d.free_gb} of {d.total_gb} GB free
                  </li>
                ))}
                <li>Memory used: {Math.round(status.memory_used_pct)}%</li>
                <li>Processor used: {Math.round(status.cpu_used_pct)}%</li>
              </ul>
            </div>
          )}

          <div className="card chat">
            <h2>Talk to Pip</h2>
            <p className="hint">
              {localAi
                ? "Pip's AI is running on this computer. Nothing you say leaves it."
                : "Pip understands simple requests. For full conversations, install Ollama and run: ollama pull llama3.2"}
            </p>
            <div className="lines">
              {chat.map((l, i) => (
                <p key={i} className={l.from}>
                  {l.text}
                </p>
              ))}
            </div>
            <form onSubmit={send}>
              <label htmlFor="msg" className="sr">
                Message Pip
              </label>
              <input id="msg" value={draft} onChange={(e) => setDraft(e.target.value)} placeholder="Try: my laptop is slow" />
              <button type="submit">Send</button>
            </form>
          </div>

          {digest && (
            <div className="card">
              <h2>Morning update</h2>
              <label className="row">
                <input type="checkbox" checked={digest.enabled} onChange={(e) => updateDigest(e.target.checked, digest.time)} />
                Send me a summary every morning
              </label>
              <label className="row">
                At
                <input type="time" value={digest.time} onChange={(e) => e.target.value && updateDigest(digest.enabled, e.target.value)} />
              </label>
              <button type="button" className="link" onClick={previewDigest}>
                Send me one now
              </button>
            </div>
          )}

          {digest && <BackgroundPanel settings={digest} onChange={changeBackground} autostart={autostart} onAutostart={changeAutostart} />}

          {pipWin && (
            <DesktopPipPanel
              value={pipWin}
              onChange={(p) => setPipWindow(p).then(setPipWin).catch((e) => say(String(e)))}
              onShowNow={() => showPipNow().catch((e) => say(String(e)))}
            />
          )}

          <StorageHistoryPanel days={diskDays} />
          <CarePanel report={care} onRefresh={loadCare} />

          <AutopilotPanel
            status={autopilot}
            recent={autoFiled}
            autoRules={rules.filter((r) => r.auto).length}
            onPause={pauseAutopilot}
            onUndo={undoAutoFiled}
            busy={busy}
          />

          <RulesPanel rules={rules} onSave={addRule} onDelete={removeRule} onAuto={changeRuleAuto} />

          {tidy && (
            <TidyPanel view={tidy} onApprove={approveToday} onReview={() => runJob("storage")} onCheck={checkTidy} onInstallers={answerInstallers} busy={busy} />
          )}

          {autonomy && <AutonomyPanel autonomy={autonomy} offers={offers} onAnswer={answer} onLevel={changeLevel} onPause={pauseOrResume} busy={busy} />}

          <ActivityPanel list={diary} onUndo={undoDiary} onUndoToday={undoToday} busy={busy} />

          <HistoryPanel entries={entries} onUndo={undoOne} busy={busy} />

          <MemoryPanel
            key={memory.name ?? ""}
            memory={memory}
            onName={(n) => changeMemory(setName(n))}
            onAdd={(t) => changeMemory(addFact(t))}
            onEdit={(id, t) => changeMemory(updateFact(id, t))}
            onDelete={(id) => changeMemory(deleteFact(id))}
            onReset={() => changeMemory(resetMemory())}
          />
        </aside>
      </main>
    </div>
  );
}
