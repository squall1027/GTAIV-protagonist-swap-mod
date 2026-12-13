# Protagonist Swap Mod — 繁體中文版（zh-TW Fork）

**By : Seifer.Tong** — 以 [Sweet-Victory/protagonist-swap-mod](https://github.com/Sweet-Victory/protagonist-swap-mod)（alpha 2.2）為基礎的繁體中文強化分支。

在 GTA VI（Xbox 版 1.0.2.1，透過 Darner／CNF(larp)／VODKA 執行環境遊玩的 PC 重編譯版本）中，即時把 Jason 或 Lucia 換成遊戲裡的任何角色：身體、服裝、動作全部跟著換，任務與自由模式都可用。

> **English (short):** A Traditional-Chinese fork of Sweet-Victory's Protagonist Swap mod (alpha 2.2) for GTA VI 1.0.2.1 under Darner / CNF / VODKA. Adds a zh-TW UI (default), a crash guard, favorites, an outfit picker with search, a configurable menu key (F4 by default), live character / moves switching, an experimental female-voice body option for Jason, wardrobe base-state fixes, and instant mod on/off. See [CHANGELOG.md](CHANGELOG.md) for the full list of changes versus upstream.

![Raul 與 Vicki 在開放世界](images/raul-and-vicki-open-world.jpg)

---

## 功能

- **繁中介面（預設）**：選單、提示訊息全部繁體中文；角色名稱保留英文原名。可切換語言，設定會記住。
- **換角色即時生效**：選了角色馬上變，不必等遊戲下一次幫角色換裝。
- **動作（Moves）即時生效**：切換走路／跑步姿态立刻套用。
- **Body 三種選項**：
  - `自己的`：用所選角色自己的身體（預設）。
  - `對方的`：借用另一位主角的身體；換角色時自動切回「自己的」，避免卡住。
  - `Lucia 的`（實驗功能，Jason 限定）：用 Lucia 的身體模組＋所選角色的外觀，讓 Jason 換女性角色時有**女性語音**。Lucia 本人的身分與語音不受影響。
- **遊戲衣櫃整合**：
  - 衣櫃選項預設「開」，換角色時也自動開啟。
  - 修正原版問題：衣櫃基底身體現在跟著**目前角色**走 — A 角色換衣是 A 的身體，換到 B 角色再換衣就是 B 的身體，不會殘留前一個角色的頭或隱形身體。
  - 修正任務「重新開始檢查點」後，另一主角故事服裝跳回預設並不停閃爍的問題。
- **服裝選擇器**：Enter 打開所選角色的服裝清單，數字鍵快速跳號，Tab 切換搜尋。最多列出 127 套。
- **我的最愛**：F 加入（上限 25），選擇器內 D 刪除；存進設定檔，重開遊戲還在。
- **快速循環（quick all）**：一鍵輪流試穿。
- **自訂選單鍵**：預設 **F4**（原版為 F5），可在選單或 `protagonist-swap.ini` 更改。
- **模組開關立即生效**：關掉模組馬上還原本人外觀，不用等。
- **當機防護（crash guard）**：模組呼叫遊戲函式出錯時會攔截並跳過該次呼叫，遊戲繼續跑，不會整個當掉。
- **單一提示 toast**：操作回饋約 1.8 秒一則，不洗版。

![Vicki 與 Raul 在劇情場景](images/vicki-and-raul-story-scene.jpg)

## 安裝

需求：GTA VI Xbox 版 **1.0.2.1**（`game_scarlett_master.exe`），搭配下列任一執行環境。模組會用 PE 表頭指紋確認遊戲版本，版本不對就自動停用，不會亂動記憶體。

### VODKA
1. 把整個資料夾解壓縮。
2. 執行 `Install for VODKA.cmd`，貼上（或拖入）含 `vodka.exe` 的資料夾。
3. 腳本會把 `for-VODKA\protagonist-swap.dll` 複製到 `<VODKA>\mods\`。
4. 照常啟動 VODKA，遊戲中按 **F4** 打開選單。

### Darner
1. 執行 `Install for Darner.cmd`。
2. 腳本會把 `for-Darner\protagonist-swap.dll` 複製到 `%LOCALAPPDATA%\darner\mods\`（或 `DARNER_HOME%\mods`）。
3. 照常啟動 Darner，遊戲中按 **F4**。

### CNF（larp）
1. 執行 `Install for CNF.cmd`，貼上（或拖入）CNF 資料夾。
2. 腳本會把 `for-CNF\winmm.dll` 放到 `larp.exe` 旁邊（winmm 代理模式，所有 winmm 函式轉發給系統原本的 DLL）。
3. 照常啟動 CNF，遊戲中按 **F4**。

**注意**
- 同一位置只能有一個 winmm.dll 代理；`vicki-mod.dll`／`vicky-swap.dll` 與本模組**不可同時使用**，安裝腳本會提醒。
- 移除模組：刪掉複製過去的那個 DLL 即可。
- 設定檔 `protagonist-swap.ini` 與紀錄檔 `protagonist-swap.log` 都放在 DLL 旁邊。log 超過 4 MB 會自動重來。

## 操作

| 按鍵 | 作用 |
|---|---|
| **F4**（可自訂） | 開／關選單 |
| 方向鍵 / Enter | 移動、選擇 |
| Enter（角色列） | 打開該角色的服裝清單 |
| 數字鍵（服裝清單） | 快速跳號 |
| Tab（服裝清單） | 切換搜尋 |
| F | 加入我的最愛（上限 25） |
| D（選擇器內） | 刪除我的最愛 |

選單開啟時，選單用到的按鍵會暫時對遊戲隱藏，不會邊選邊觸發遊戲操作。

![Raul 遊戲畫面](images/raul-gameplay.jpg)

## 已知限制

- `Body：Lucia 的` 為**實驗功能**：語音是女性的，但部分場景（過場、任務指定演出）仍可能以遊戲原本的邏輯為準。
- 使用 SDL 的 PlayStation 手把按鍵不在隱藏範圍內（鍵盤按鍵有隱藏）。
- 只支援遊戲版本 1.0.2.1；其他版本模組會保持關閉並寫進 log。
- 服裝清單只顯示編號，不顯示名稱（遊戲資料中沒有可靠的名稱來源）。

## 從原始碼建置

```
cd source
cargo build --release
```

產物在 `source/target/release/protagonist_swap.dll`：
- Darner／VODKA：改名為 `protagonist-swap.dll` 放進 `mods` 資料夾。
- CNF：改名為 `winmm.dll` 放在 `larp.exe` 旁。

唯一依賴是 `windows-sys`，無需其他工具鏈。

## 銘謝

- **By : Seifer.Tong** — 繁中化、當機防護、我的最愛、服裝選擇器、自訂選單鍵、衣櫃基底修正、女聲實驗等本分支的所有修改。
- [Sweet-Victory](https://github.com/Sweet-Victory) — 原版 Protagonist Swap mod 與 Vicky mod 的作者，本分支的基礎。

修改明細請見 [CHANGELOG.md](CHANGELOG.md)。授權沿用原專案（見 [LICENSE](LICENSE)）。