import { useId, useRef, useState } from "react";
import { useClock, useConfig, useFitWindow, usePausedState, usePolled, useTheme } from "../hooks";
import { ipc } from "../ipc";
import { todoView, type Due, type TodoItem } from "../todo";
import "../styles/todo.css";

/** What only the user can do: how many things, which one first, and by when. */
export function TodoWidget() {
  const { config } = useConfig();
  const [paused] = usePausedState();
  const { state, reload } = usePolled(ipc.getTodos, 60_000, paused);
  const now = useClock(30_000);
  const root = useRef<HTMLDivElement | null>(null);
  useTheme(config);
  useFitWindow(root);

  return (
    <div className="widget todo" ref={root}>
      {state?.value ? (
        <List items={state.value} now={now} reload={reload} />
      ) : (
        <>
          <header className="widget-head" data-tauri-drag-region>
            <span data-tauri-drag-region>To do</span>
          </header>
          {state === null ? (
            <p className="todo-note">Reading your list…</p>
          ) : state.error === null ? (
            <p className="todo-note">
              Nothing to show yet. This widget reads the file todo.json in the Dev Cockpit folder,
              which does not exist.
            </p>
          ) : (
            <>
              <p className="todo-note">The list could not be read. It will try again in a minute.</p>
              <p className="widget-detail">{state.error}</p>
            </>
          )}
        </>
      )}
    </div>
  );
}

interface ListProps {
  items: TodoItem[];
  now: number;
  reload: () => Promise<void>;
}

function List({ items, now, reload }: ListProps) {
  const today = new Date(now).toDateString();
  /** Ticks on their way to the file, shown before it has them. */
  const [saving, setSaving] = useState<Record<string, boolean>>({});
  /** The day an item was ticked here. The list itself does not say when. */
  const [tickedOn, setTickedOn] = useState<Record<string, string>>({});
  const [failed, setFailed] = useState<Failure | null>(null);
  const [showAll, setShowAll] = useState(false);

  const view = todoView(
    items.map((i) => ({ ...i, done: saving[i.id] ?? i.done })),
    now,
  );
  const doneToday = view.done.filter((i) => tickedOn[i.id] === today);
  const doneBefore = view.done.filter((i) => tickedOn[i.id] !== today);

  const tick = async (item: TodoItem) => {
    if (item.id in saving) return;
    const done = !item.done;
    setFailed(null);
    setSaving((cur) => ({ ...cur, [item.id]: done }));
    if (done) setTickedOn((cur) => ({ ...cur, [item.id]: today }));
    try {
      await ipc.setTodoDone(item.id, done);
      await reload();
    } catch (e) {
      setFailed({ id: item.id, text: "Not saved. Try again.", cause: String(e) });
    }
    setSaving(({ [item.id]: _, ...rest }) => rest);
  };
  const open = (item: TodoItem, url: string) => {
    setFailed(null);
    ipc
      .openTodoLink(url)
      .catch((e) => setFailed({ id: item.id, text: "The link did not open.", cause: String(e) }));
  };
  const row = (item: TodoItem, due: Due | null = null) => (
    <Row
      key={item.id}
      item={item}
      due={due}
      failed={failed?.id === item.id ? failed : null}
      onTick={() => tick(item)}
      onOpen={(url) => open(item, url)}
    />
  );

  return (
    <>
      <header className="widget-head" data-tauri-drag-region>
        <h2 data-tauri-drag-region>{view.headline}</h2>
        <span className="todo-next" data-tauri-drag-region>
          {view.late && <b data-tauri-drag-region>{view.late}</b>}
          {view.next}
        </span>
      </header>
      {view.dated.length > 0 && <ul role="list">{view.dated.map((r) => row(r.item, r.due))}</ul>}
      {view.anyTime.length > 0 && (
        <>
          {view.dated.length > 0 && <h3>Any time</h3>}
          <ul role="list">{view.anyTime.map((r) => row(r.item))}</ul>
        </>
      )}
      {doneToday.length > 0 && <ul role="list">{doneToday.map((i) => row(i))}</ul>}
      {doneBefore.length > 0 && (
        <>
          <button className="todo-fold" aria-expanded={showAll} onClick={() => setShowAll(!showAll)}>
            <span>
              {doneBefore.length} {doneToday.length > 0 && "more "}done
            </span>
            <span className="todo-fold-action">{showAll ? "Hide" : "Show"}</span>
          </button>
          {showAll && <ul role="list">{doneBefore.map((i) => row(i))}</ul>}
        </>
      )}
    </>
  );
}

interface Failure {
  id: string;
  text: string;
  cause: string;
}

interface RowProps {
  item: TodoItem;
  due: Due | null;
  failed: Failure | null;
  onTick: () => void;
  onOpen: (url: string) => void;
}

/** The label reaches over the whole row, so a click anywhere but on a link ticks it. */
function Row({ item, due, failed, onTick, onOpen }: RowProps) {
  const id = useId();
  return (
    <li className={item.done ? "done" : undefined}>
      <input
        type="checkbox"
        id={id}
        checked={item.done}
        onChange={onTick}
        aria-describedby={`${id}-detail ${id}-due`}
      />
      <div className="widget-text">
        <label
          className="widget-name"
          htmlFor={id}
          // The row moves away when it is ticked: the second click of a
          // double click would tick the one that took its place.
          onClick={(e) => e.detail > 1 && e.preventDefault()}
        >
          {item.title}
        </label>
        {!item.done && (item.detail || item.links.length > 0) && (
          <div className="widget-detail">
            <span className="todo-detail" id={`${id}-detail`}>{item.detail}</span>
            {item.links.map((l) => (
              <button key={l.url} className="text-btn" title={l.url} onClick={() => onOpen(l.url)}>
                {l.label || "Open"}
              </button>
            ))}
          </div>
        )}
        {failed && (
          <div className="widget-detail todo-failed" role="alert" title={failed.cause}>
            {failed.text}
          </div>
        )}
      </div>
      {due && (
        <div className={`todo-due ${due.level}`} id={`${id}-due`}>
          <b>{due.label}</b>
          <span className="widget-detail">{due.date}</span>
        </div>
      )}
    </li>
  );
}
