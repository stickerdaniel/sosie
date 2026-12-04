const worker = new Worker("/csp-check/worker.js", { type: "module" });

window.check = (target) =>
  new Promise((resolve) => {
    worker.onmessage = ({ data }) => resolve(data);
    worker.postMessage(target);
  });
