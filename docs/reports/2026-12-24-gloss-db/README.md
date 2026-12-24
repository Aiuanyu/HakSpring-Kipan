# gloss.db: one row per reading (2026-12-24)

Stage 1 of the pocket dictionary rework: data only, no UI change. Rules: `docs/hakfa/gloss-db.md`. "Before" is the database built on 2026-11-04 with the previous builder, "after" is this change on the same HakSpring data (certification 115, MOE 20261020).

## Numbers

| | Before | After |
|---|---|---|
| Rows | 125,245 | 149,733 |
| (word, lect) pairs | 125,245 | 123,701 |
| … with more than one reading | 0 | 18,914 (7,024 not counting regional readings) |
| Rows whose reading belongs to another word | 1,500 | 0 found |
| Rows with several readings in one string | 9,870 | 0 |
| Rows with tone numbers | 74,370 | 0 |
| Empty readings and 此腔無此詞條 | 10 | 0 |
| File (gzip) | 35.3 MB (14.6 MB) | 37.7 MB (12.9 MB) |
| File with `--gloss full` (gzip) | – | 42.9 MB (15.1 MB) |

"Belongs to another word" counts old rows holding one plain reading that the source does not give for that word in that lect (859 outside Southern Sixian, 641 in it, the latter including Northern readings shown as Southern).

(word, lect) pairs went down because 656 rows had an unsplit `甲／乙` as their word, because words from Southern-only blocks 【】 were also listed under Sixian, and because of the Southern Sixian rule below.

## Five words

| 詞 | 腔 | 修前 | 修後 |
|---|---|---|---|
| 行 | 四縣 | hǎng | hǎng、hǒng、hen |
| 行 | 南四縣 | hǎng | hǎng、hǒng、hen |
| 行 | 海陸 | hang | hang、hong、hēn |
| 行 | 大埔 | hǎng | hǎng、hǒng、hèn |
| 行 | 饒平 | hang | hang、hong、hén；卓蘭、桃園、平鎮：hàng、hòng；卓蘭、平鎮、竹北：hen |
| 行 | 詔安 | hàng | hàng、hòng、hen |
| 好 | 四縣 | hau | hau、hò |
| 好 | 南四縣 | hau | hau、hò |
| 好 | 海陸 | hǎu | hǎu、hó |
| 好 | 大埔 | hàu | hàu、hô |
| 好 | 饒平 | hàu | hàu、hò；卓蘭、桃園、平鎮：hâu、hô |
| 好 | 詔安 | hôo | hôo |
| 重 | 四縣 | cǔng | cúng、cǔng、qiǔng、cung、dong |
| 重 | 南四縣 | cǔng | cúng、qiǔng、cung、dong |
| 重 | 海陸 | chung (bǔi) | chùng、chung、chiung、chūng、diǒng |
| 重 | 大埔 | chǔng (rhěn) | chūng、chǔng、chùng、diòng |
| 重 | 饒平 | chǔng | chǔng、chiung、chúng、diòng；卓蘭、桃園：cǔng |
| 重 | 詔安 | chǔng | chǔng、chùng、diǒng |
| 春 | 四縣 | lòn | cún |
| 春 | 南四縣 | (nòn) | cún |
| 春 | 海陸 | chun53 | chùn |
| 春 | 大埔 | chun33 | chūn |
| 春 | 饒平 | chǔn | chǔn；卓蘭、桃園：cǔn |
| 春 | 詔安 | chin11 | chǐn |
| 拳頭 | 四縣 | kiěn těu mǎ | kiěn těu |
| 拳頭 | 南四縣 | kiǎn těu | kiǎn těu |
| 拳頭 | 海陸 | kien55 teu55 | kien teu |
| 拳頭 | 大埔 | kiěn/kiǔn těu mǎ (kiěn/kiǔn těu) | kiěn těu、kiǔn těu |
| 拳頭 | 饒平 | kien55 teu55 | kien teu；卓蘭、平鎮：kièn tèu |
| 拳頭 | 詔安 | kun53 teu53 | kùn tèu |

## Checks

- `tools/check_hakfa_gloss_db.py`, all source rows in both directions: 137,621 plain cells found reading for reading, 10,835 cells with notation covered syllable by syllable, all 149,733 rows traced to a source cell. 0 exceptions apart from the rows in `left-out.tsv`. 59 cells with glued tone numbers are not covered by the reading-for-reading rule. Of the rows, 10,863 come from the MOE column 方言點 (CSV only); for these the check confirms the word and lect, not the spelling.
- Cross-check with the candidate pipeline (`extract_and_build.js --dump-records`), an independent parser of the same data: up to 24 differences per lect were read. Each came from a deliberate rule here (Southern Sixian, place labels, number words) or from a defect there (see below).
- 200 rows read by hand against the source, 100 of them with notation or a place label: 0 errors.

## Left out or doubtful: `left-out.tsv`

| Kind | Rows | Meaning |
|---|---|---|
| 拆不成對 | 13 | words and readings cannot be paired, or the reading is unreadable (`tai553 se553`); only what is certain is kept |
| 音節數有疑問 | 23 | syllables and characters differ in number; pairing certain, reading kept |
| 無讀音 | 3 | upstream reading is empty |
| 來源殘留數字調 | 58 | upstream missed a space (`cu11e31`); converted to tone marks here |
| 南四縣無讀音 | 448 | certification rows with no Southern Sixian mark and no confirmed derived reading |
| 方言點無收 | 523 | place column gives another word form, or cannot be read |

These are upstream data; nothing was changed in HakSpring.

## Seen on the way, not changed

`extract_and_build.js` glues two readings together when a Raoping cell has a whole-word parenthesis without a space: `平等` `pin dènpiang dèn`, `牙膏` `nga gǎunga gǒ`, `屋下` `vùg hǎvùg kǎ`. Those reach the shipped candidate dictionary.
