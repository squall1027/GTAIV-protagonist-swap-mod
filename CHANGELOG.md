# 修改明細（CHANGELOG）

本分支（**By : Seifer.Tong**）相對於上游 [Sweet-Victory/protagonist-swap-mod](https://github.com/Sweet-Victory/protagonist-swap-mod) **alpha 2.2** 的全部修改。

## alpha 2.2-zhTW (barber fix 2) — 2026-12-27

### 行為修正
- **女角色（Lucia）沙龍換髮仍被鎖死**：前一個 barber fix 只守住「基底≈ped 當前身體」的小偏差（Jason 的情況，log 可見大量 `the barber's hair: left as the game has it`）。但遊戲把 Lucia 的衣櫃基底 `0x10025` 維持成**她自己的身體**（約 33 件），而她扮演 Mandy 時 ped 渲染的是 Mandy 的身體（約 39 件）——兩者相差整個換身 delta（約 7 件），超過 `hair_edit` 的 ≤3 門檻，於是不被當成髮型編輯，走過期基底改寫，把沙龍剛寫進基底的新髮洗回舊髮；每次確認都還原，髮型永遠固定。且就算保留 Lucia-body 基底，Auto 也會因「含 Lucia 身體」拒絕該服裝。
  修法：`fit_states` 新增專屬分支——當基底實際上是「lead 自身身體＋換角以來合成過的小編輯（≤3 件 removed、≤3 件 added，全在 `COMPOSED_SEEN`）」時，辨識為沙龍髮型編輯，把基底改寫成**角色身體＋新髮**（`want` 去掉編輯移除的舊髮、加上編輯新增的新髮），而非原樣保留 Lucia 身體。如此衣櫃服裝顯示沙龍選的髮型，Auto 也放行（不含 Lucia 身體）。Jason 的基底本就是角色身體，此分支不觸發，原守衛完全不變。
- **髮型編輯日誌獨立預算**：新增 `HAIR_SAID`（開新場次歸零），兩條 barber 分支的 log 不再受 merge 日誌 300 條上限影響——先前 Jason 的沙龍把額度用光，導致 Lucia 沙龍的基底判定完全靜默、無從診斷。
- 三個執行環境的 DLL 同步重建（`for-CNF/winmm.dll`、`for-Darner/`、`for-VODKA/`）。

## alpha 2.2-zhTW (barber fix) — 2026-12-25

### 行為修正
- **沙龍換髮被鎖死（重大修正）**：`fit_states` 的過期基底守衛拿「ped 當前身體」比對衣櫃基底；沙龍確認換髮時遊戲已把新髮型寫進基底、ped 卻還穿舊髮型，差了幾個 piece 就被誤判成換角色殘留的舊身體，基底被清空寫回舊髮型——每次確認都还原，髮型永遠固定同一個。沙龍預覽不受影響，只有「確認」那一下被擋。
  修法：新增 `COMPOSED_SEEN`（換角色以來遊戲合成過的 piece 白名單；換角色、開新場次時清空）。基底與 ped 身體只差 ≤3 件、且差異件全在白名單內（＝沙龍預覽過的髮型，不是別角色的身體）→ 接受基底、不重寫；換角後的舊身體守衛原樣生效。log 新增 `... (the barber's hair): left as the game has it`。
- 三個執行環境的 DLL 同步重建（`for-CNF/winmm.dll`、`for-Darner/`、`for-VODKA/`）。

## alpha 2.2-zhTW (wardrobe fix) — 2026-12-18

### 行為修正
- **Auto 下衣櫃換不了衣服（重大修正）**：`Body: Own` 時遊戲衣櫃把每件衣服都合成在 Lucia 自己的身體上，Auto 的「衣服含 Lucia 身體＝做給 Lucia 本人的衣服」規則（`worn_under` 的 `hers`）於是把玩家在衣櫃選的每件衣服都誤判為 Lucia 本人衣服，秒換回 F5 選的外觀——衣櫃永遠固定同一件（紅色連身衣）。ini 的 `wardrobe = on` 對 Lucia 讀成 Auto，重開後必現（選單剛換角色時是真 On，故暫時正常）。
  修法：新增 `WARDROBE_APPLIER`（`game+0x3eb92a7`，衣櫃「從 state 著裝」的 script applier）；`state_put_on`（同一呼叫鏈中先於 `outfit_entered` 觸發）把該 ped 標記為「衣櫃選的」，`outfit_entered` 的 Auto 分支放行該件、不換回。任務／劇情強制換裝走其他 applier，仍受 Auto 守衛，swap 保護不變。log 新增 `dressed in the wardrobe's pick (Auto: let through)`。
- 三個執行環境的 DLL 同步重建（`for-CNF/winmm.dll`、`for-Darner/`、`for-VODKA/`）。

## alpha 2.2-zhTW (crash guard) — 2026-12-13

### 介面與語言
- **繁體中文介面（預設）**：選單、提示、log 以外的所有文字繁中化；角色名稱保留英文原名。語言選擇持久化到 `protagonist-swap.ini`。
- **選單鍵改為 F4 並可自訂**：上游 2.2 的「任意按鍵擷取」方式未採用，改為固定按鍵清單（`MENU_KEYS`），預設 F4；可在選單「選單鍵」列或 ini 更換。
- **單一提示 toast**：操作回饋整併為約 1.8 秒的單則提示，不再多則堆疊。
- **選擇器序號**：角色與服裝清單顯示序號，方便對照。

### 新功能
- **當機防護（`guard.rs`，新增）**：以向量式例外處理攔截模組呼叫遊戲函式時的存取違規（0xC0000005）與中斷點（0x80000003），跳過該次呼叫並記 log，遊戲不中斷。所有模組→遊戲的呼叫都經過 `guard::call`／`gcall`。
- **我的最愛**：F 加入（上限 25）、選擇器內 D 刪除；存進 ini，跨場次保留。
- **服裝選擇器**：角色列按 Enter 打開該角色的服裝清單（上限 127 套，只列編號不列名稱——遊戲資料無可靠名稱）；數字鍵快速跳號；Tab 切換搜尋。
- **快速循環（quick all）**：一鍵輪流試穿角色。
- **本人服裝**：所選角色為主角本人（key == 0）時提供「本人」選項，穿回自己的預設外觀。
- **Body 第三選項「Lucia 的」（實驗，Jason 限定）**：ped 用 Lucia 的身體模組＋所選角色的外觀，達成女性語音；Lucia 本人的身分與語音完全不動。
- **換角色時衣櫃自動開啟**：新角色的遊戲衣櫃選項自動切到「開」。

### 行為修正
- **換角色／動作即時生效**：不必等遊戲下一次換裝，選擇後立刻套用。
- **Body「對方的」自動歸還**：換角色時自動切回「自己的」，避免借用的身體殘留造成鎖定；借出的身體數秒後歸還（Test 22 機制沿用）。
- **衣櫃基底身體跟著目前角色（重大修正）**：遊戲為每位主角快取一份衣櫃基底 state，模組換角色時遊戲不會更新它，導致：
  - 同性別角色換裝被鎖（舊身體與新身體夠像而誤判）；
  - 換到 B 角色後衣櫃仍用 A 的身體（殘留 A 的頭）；
  - 透明人（衣服浮空、沒有身體）。
  修法：`fit_states` ON 路徑以嚴格包含判斷（基底須完整持有目前 ped 的身體 pieces、外來件≤1/3）偵測過期基底，只重寫**基底**、保留衣櫃疊加層；身體來源優先用遊戲函式 `0x1ad8e10` 對活 ped 即時填 state（`ped_body`），因部分角色 look 0 永遠合成 0 件。基底歸屬以 `Lead::base_id`＋`BASE_OF` 對照表學習，並防止跨主角誤寫。
- **任務檢查點重啟的閃爍修正**：移除單一主角時的後備重寫（曾誤寫另一主角的基底 0x10025，造成故事服裝與預設服裝互搶、人物不停閃爍）；只重寫已確認歸屬的基底。
- **模組開關立即生效**：`dress_player`／`take_off` 的 ped 歸屬改用**設定值**（而非還原過程中會變 false 的即時旗標）＋實際 model 判斷，關掉模組立刻還原本人外觀。
- **衣櫃預設「開」**（新安裝的預設值）。

### 併入上游 2.2
- VODKA 執行環境支援（`for-VODKA/`、`Install for VODKA.cmd`、文件）——上游 2.2 的功能，已併入。

### 刻意不併入的上游功能
- **遠端控制（remote control）**：本分支不含。
- **F6／自動測試（autotest）研究機制**：alpha 2.1 合併時即排除，維持只帶功能。
- **任意按鍵擷取式選單鍵**：以固定 `MENU_KEYS` 清單＋自訂選項取代。

### 其他
- 銘謝 **「By : Seifer.Tong」** 加入選單與文件。
- 三個安裝腳本的按鍵說明由 F5 更新為「F4（可自訂）」。
- 新增 `.gitignore`（排除 `source/target/`、log、ini）。
- README 全面改寫為繁中（含簡短英文摘要）。

---

## 歷史（本分支內部迭代）

- **alpha 2.1-zhTW**：繁中化、當機防護、我的最愛、選擇器、快速循環、本人服裝、自訂選單鍵、即時換角／動作、Body 自動歸還、衣櫃預設開、Lucia 女聲實驗；合併上游 2.1 功能（排除測試機制）。
- **alpha 2.0-zhTW**：首個繁中版本（F5→F4、兩個 Local Swim F 角色、繁中預設持久化）。