// The app's own debug panel, which any game against the computer offers. With it a board like that of a long game is
// there at once. It needs `installProbe` in the page, to know when the engine is done.
import { expect, type Locator, type Page } from "@playwright/test";
import { untilQuiet } from "./soloSpeedProbe";

export async function inDebugPanel(page: Page, fill: (panel: Locator) => Promise<void>) {
  await page.keyboard.press("Backquote");
  const panel = page.locator("div.fixed").filter({ has: page.getByText("Debug Panel", { exact: true }) }).last();
  await panel.getByRole("button", { name: "actions", exact: true }).click();
  await fill(panel);
  await panel.getByRole("button", { name: "×", exact: true }).click();
  await expect(panel).toBeHidden();
  await untilQuiet(page);
}
export const field = (panel: Locator, label: string) =>
  panel.locator("label").filter({ hasText: new RegExp(`^${label}$`) }).locator("xpath=..");

export async function openForm(panel: Locator, tab: string, form: RegExp) {
  await panel.getByRole("button", { name: tab, exact: true }).click();
  const header = panel.getByRole("button", { name: form });
  if ((await header.textContent())!.endsWith("+")) await header.click();
}

export async function createCards(page: Page, panel: Locator, name: string, zone: "Hand" | "Battlefield", count: number, asToken = false) {
  await openForm(panel, "Create", /^Create Card\s*[+−]$/);
  await field(panel, "Card Name").getByRole("textbox").fill(name);
  const zones = field(panel, "Zone").getByRole("button");
  if ((await zones.textContent())!.trim() !== zone) {
    await zones.click();
    await page.getByRole("option", { name: zone, exact: true }).click();
  }
  await field(panel, "Copies").getByRole("spinbutton").fill(String(count));
  if (zone === "Battlefield") await panel.getByRole("checkbox", { name: "Create as token" }).setChecked(asToken);
  await panel.getByRole("button", { name: "Create Card", exact: true }).click();
  await expect(panel.getByText("CreateCard applied", { exact: true })).toBeVisible({ timeout: 120_000 });
}

export async function createTokens(panel: Locator, source: string, body: RegExp, count: number) {
  await openForm(panel, "Create", /^Create Token \(Catalog\)\s*[+−]$/);
  await field(panel, "Search").getByRole("textbox").fill(source);
  await panel.getByRole("button", { name: body }).first().click();
  await field(panel, "Copies").getByRole("spinbutton").fill(String(count));
  await panel.getByRole("button", { name: "Create Selected Token", exact: true }).click();
  await expect(panel.getByText("CreateToken applied", { exact: true })).toBeVisible({ timeout: 120_000 });
}
