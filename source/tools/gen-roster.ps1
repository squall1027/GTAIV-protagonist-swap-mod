# Writes src\roster.rs: the story characters the mod offers, from the `peds` list of Menyoo DX12's
# names.json (joeplenty/menyoo-dx12, MIT licence): every model named cs_*, with its 64-bit model
# key, an id (the model's name without cs_) and the name shown in the menu. Nothing of the game
# is read; the list holds names and keys only.
#
#   powershell -File tools\gen-roster.ps1 -Names <path to names.json>
param([Parameter(Mandatory)][string]$Names)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $PSScriptRoot

# The ids and names the earlier versions gave the characters they offered: kept, so that a settings
# file of an earlier version still names the same character.
$kept = @{
    'cs_nastydimez_baelux'     = @('baelux', 'Bae-Luxe')
    'cs_nastydimez_roxyrashad' = @('roxy', 'Roxy')
    'cs_boobie_ike'            = @('boobie', 'Boobie Ike')
    'cs_drequan'               = @('drequan', "Dre'Quan")
    'cs_brian_heder'           = @('brian', 'Brian Heder')
    'cs_mia_caminos'           = @('mia', 'Mia')
    'cs_lori_heder'            = @('lori', 'Lori')
}
# Not a character: the stand-in the game uses in cutscenes.
$left_out = @('cs_null')

# Ambient peds (not cs_*) offered in addition to the story characters, from the same names.json:
# id, menu name, model (its key is read from the file), kind.
$extras = @(
    @('local_swim_f',      'Local Swim (F)',        'a_f_x_aa_local_swim_mixed_mid_00',  'f'),
    @('local_swim_high_f', 'Local Swim (High) (F)', 'a_f_x_aa_local_swim_mixed_high_00', 'f')
)

# Women and men, told by the name alone (2026-12-07; nothing in the list says it, and nothing of
# the game was read for it). Everyone in neither list is "not told by the name": a role
# ("Hotel Bartender") or a name that can be either ("Jordan"). The picker puts a lead's own kind
# first and marks the other kind as experimental; a wrong entry here only puts someone in the
# wrong group.
$women = -split @'
alicia andrea annabelle bianca_celestino briana cal_sister camila_fuentes cecilia_richardson
cellerica_cassie cellerica_jenna cellerica_lauren cellerica_megan cellerica_natalie cerise darianna
debora emelda erin_henshaw evelyn_andrews farmer_wendy hammerlady hotel_widow hotelwoman iris
isabella jacki jada_watts janet janice jaylah kat lexy_campbell linda liz_jackson lorena_caminos
lori_heder mam_matthews mandy marissa_tercio marta_ruiz maryam_ansari mia_caminos missy mommy
monalisa nancy_buchanan nastydimez_baelux nastydimez_roxyrashad nicole petra_navarro pricilla_pace
raina_koleva rhonda rita rosella_gallo selina shanese shirley_baker stefanie swamp_witch valentina
vanessa vicki yolanda yvonne zaria_luckett
'@
$men = -split @'
abe_gonzales abel alvan_west andres_deleon andrew_node andy arnold_rubio artim beau_carson
benedict_halifax benicio_banda bert big_mike billy bledar boobie_ike bret_vogel brian_bradley
brian_heder buck_wilder bud buddy_krever burim cal cal_brother_in_law carter_abbott cesar_navarro
chart_bachelor chart_bestman chart_friend chester chester_fuller chuck cullen danny dante_fresh
dardan dave dealergoon_joe dealergoon_milton diego_lamora dodo_steve donatello_lambrini donnie doug
dr_bill dr_ray_dangelo drequan dylan_mac elonzo emilio_rayos enrique_romero erjon ernesto
fabien_larouche farmer_ronny felipe felixtheten florencio floyd_martin francisco_delgado frank
freddie gabriel gil_reynolds giorgio_gallo gustavo_herrera hank hector_bookie herbert_watson
hollow_earther hotel_playboy jackson_strap jalen_wang jasir jeff jeremy jerry_turner jimmy_de_santa
jimmy_speargunguy joe_lannuzzi joey jose_bermudez judd_beavan justin_tipman kamal karim
kenny_brewster kent_andrews kent_paul kenton_rees kevin_kueh kordell_grant kyle lance_the_dancer
lavaughn levi little_sal lucia_dad luis maleek_rivers manny_muscles manuel marcel marco
mario_the_dancer marv_carpenter mattia merman mike_jimenez mister_mangrove moses_watkins naked_john
nate_bozer noah nolan_crockett omar_dawoud papa_audacity percy pete_galecki phil_cassidy phil_jr
pilot_pete rafanavarro randy_kozlov raul raymond ricky_billysgang ricky_miller rob_car_salesman
rocky_chavez roman_olson roscoe royce santiago_lamora santino shane theo thiago todd_bancroft tyler
tyrone_havenall tyrone_russo vinny_capsik wade_howard wesley_simmons wyman yago_jimenez
yasmani_cabrera zach zeek
'@

$json = [IO.File]::ReadAllText($Names, [Text.Encoding]::UTF8) | ConvertFrom-Json
$rows = foreach ($p in $json.peds.PSObject.Properties) {
    $model = [string]$p.Value.model
    $extra = $extras | Where-Object { $_[2] -eq $model } | Select-Object -First 1
    if ($extra) {
        [pscustomobject]@{ Id = $extra[0]; Name = $extra[1]; Key = [Convert]::ToUInt64($p.Name.Substring(2), 16); Kind = $extra[3]; Bare = $extra[0] }
        continue
    }
    if ($model -notlike 'cs_*' -or $left_out -contains $model) { continue }
    $id = $model.Substring(3); $name = [string]$p.Value.name; $bare = $id
    $kind = if ($women -contains $bare) { 'f' } elseif ($men -contains $bare) { 'm' } else { '?' }
    if ($kept.ContainsKey($model)) { $id = $kept[$model][0]; $name = $kept[$model][1] }
    if (-not $name) { $name = $id }
    [pscustomobject]@{ Id = $id; Name = $name; Key = [Convert]::ToUInt64($p.Name.Substring(2), 16); Kind = $kind; Bare = $bare }
}
$rows = $rows | Sort-Object @{ Expression = { $_.Name.ToLowerInvariant() } }, Id
if (($rows.Id | Sort-Object -Unique).Count -ne @($rows).Count) { throw 'two characters with the same id' }
$unknown = @($women + $men | Where-Object { $rows.Bare -notcontains $_ }); if ($unknown) { throw "named as a woman or a man but not in the list: $($unknown -join ', ')" }
$both = @($women | Where-Object { $men -contains $_ }); if ($both) { throw "named as both: $($both -join ', ')" }

$sb = New-Object Text.StringBuilder
[void]$sb.Append("//! The story characters the mod offers: id (as the settings file names it), name (as the menu`n")
[void]$sb.Append("//! shows it) and 64-bit model key. Written by tools\gen-roster.ps1 from the ``peds`` list of`n")
[void]$sb.Append("//! Menyoo DX12 3.1.0's names.json (joeplenty/menyoo-dx12, MIT licence): its models named cs_*.`n")
[void]$sb.Append("//! Sorted by name. Not every one of them can be worn: the menu says so when one cannot.`n")
[void]$sb.Append("//! The last field: b'f' a woman, b'm' a man, b'?' not told by the name (the lists are in the`n")
[void]$sb.Append("//! script; they were made from the names alone).`n`n")
[void]$sb.Append("#[rustfmt::skip]`npub const ALL: &[(&str, &str, u64, u8)] = &[`n")
foreach ($r in $rows) {
    $n = $r.Name.Replace('\', '\\').Replace('"', '\"')
    $k = '{0:x16}' -f $r.Key
    [void]$sb.Append(('    ("{0}", "{1}", 0x{2}_{3}_{4}_{5}, b''{6}''),' -f $r.Id, $n, $k.Substring(0, 4), $k.Substring(4, 4), $k.Substring(8, 4), $k.Substring(12, 4), $r.Kind) + "`n")
}
[void]$sb.Append("];`n")
[IO.File]::WriteAllText((Join-Path $here 'src\roster.rs'), $sb.ToString(), (New-Object Text.UTF8Encoding($false)))
"src\roster.rs written: $(@($rows).Count) characters: $(@($rows | Where-Object Kind -eq 'f').Count) women, $(@($rows | Where-Object Kind -eq 'm').Count) men, $(@($rows | Where-Object Kind -eq '?').Count) not told by the name"
