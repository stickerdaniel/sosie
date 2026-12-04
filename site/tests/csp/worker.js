self.onmessage = async ({ data: target }) => {
  const bytes = await (await fetch("/csp-check/empty.wasm")).arrayBuffer();
  const wasm = await WebAssembly.instantiate(bytes).then(
    () => "instantiated",
    (error) => `${error.name}: ${error.message}`,
  );
  const reach = await fetch(target).then(
    () => "reached",
    () => "refused",
  );
  self.postMessage({ wasm, fetch: reach });
};
