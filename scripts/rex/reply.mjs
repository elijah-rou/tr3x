
export async function terminal({ chat, key, layers, until, shows }) {
  key(chat, "tab");
  const model = await until(() => layers().find(b => b.block_id !== chat.block), () => "Tab did not open Model");
  const modelPicker = { session: chat.session, block: model.block_id };
  await shows(modelPicker, "Fast");
  key(modelPicker, "esc");
  await until(() => layers().length === 1, () => "Model picker still open");
  console.log("Tab opened Model from ordinary Reply and Escape dismissed it");
}
