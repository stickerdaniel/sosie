export const PULL = {
  key: "rv-pull-tasks",
  baseKey: "rv-tasks-base",
  headKey: "rv-tasks-head",
  title: "Task list review fixtures",
  base: "fixture-task-review-base",
  head: "fixture-task-reviews",
  body: "Reviews on this pull request are task list fixtures for sosie. It stays open and is never merged.",
  baseMessage: "Add the base file of the task list review fixtures",
  headMessage: "Change the file that the task list review fixtures comment on",
};

export const FILES = {
  "docs/release.md": {
    base: "# Release\n\nThe release has three steps.\n\nEach step runs on main.\n",
    head: "# Release\n\nThe release has four steps.\n\nEach step runs on main.\n\nEach step has an owner.\n",
  },
};

const R = "RIGHT";

export const REVIEWS = [
  {
    key: "rv-t1",
    body: "Task list fixtures in a whole review:\n\n- [x] read the diff\n- [ ] run the release steps\n  - [ ] tag the commit\n- [ ] approve the change once every step has run on main",
    comments: [
      { key: "t1-task-thread", class: "plain-context", path: "docs/release.md", at: [R, "Each step has an owner."], body: "Before the merge:\n\n- [x] name the owners\n- [ ] link each step to its owner\n  - [ ] sign the tag\n- a plain item between tasks\n- [ ] check the step count once the fourth step lands on main" },
    ],
  },
];

export const SINGLES = [
  { key: "t2-task-loose", class: "plain-context", path: "docs/release.md", at: [R, "The release has four steps."], body: "4. [x] A loose finished task.\n\n   A second paragraph inside the same task.\n\n5. [ ] A loose open task." },
];
