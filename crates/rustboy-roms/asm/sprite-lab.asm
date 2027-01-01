; SPRITE LAB - play the four sound channels while the band dances.
; Up/Down pick a channel, Left/Right its note, A plays, B changes the tone,
; Start toggles the backing beat, Select its tempo.
;
; The scene uses a chain of STAT interrupts: three parallax
; bands by changing SCX, then inverted colours for the panel by changing BGP.

CHANNELS     equ 4
JUMP_FRAMES  equ 16
METER_FULL   equ 24
HOLD_FRAMES  equ 40 ; the beat leaves a channel alone after a live note
FLOOR_Y      equ 56
STEPS        equ 32

LINE_MID     equ 31
LINE_NEAR    equ 55
LINE_PANEL   equ 79
LINE_NEVER   equ 200

T_METER      equ $01 ; empty to full in five tiles
T_SCENE      equ $61 ; "a": scenery maps are written as text
T_DANCER     equ $80 ; two dancers, two frames each
T_NOTE       equ $88
T_CURSOR     equ $8a

PANEL        equ WINDOW_MAP
PANEL_BPM    equ PANEL + 13
PANEL_ROWS   equ PANEL + 2 * 32

  rsset wGame
wSelected    rb 1
wNote        rb CHANNELS ; 0-15, index into Scale or NoisePitch
wTone        rb CHANNELS ; 0-3
wJump        rb CHANNELS ; frames left in the air
wMeter       rb CHANNELS
wHold        rb CHANNELS
wBeat        rb 1
wTempo       rb 1
wStepTimer   rb 1
wStep        rb 1

  rsset hGame
hFar         rb 1
hMid         rb 1
hNear        rb 1

; Runs at the start of a band's last line and switches in its HBlank.
Stat:
  push af
.wait:
  ldh a, [rSTAT]
  and 3
  jr nz, .wait
  ldh a, [rLYC]
  cp LINE_MID
  jr z, .mid
  cp LINE_NEAR
  jr z, .near
  ld a, %00011011
  ldh [rBGP], a
  ld a, LINE_NEVER
  jr .done
.mid:
  ldh a, [hMid]
  ldh [rSCX], a
  ld a, LINE_NEAR
  jr .done
.near:
  ldh a, [hNear]
  ldh [rSCX], a
  ld a, LINE_PANEL
.done:
  ldh [rLYC], a
  pop af
  reti

GameVBlank:
  ldh a, [hFar]
  ldh [rSCX], a
  ld a, %11100100
  ldh [rBGP], a
  ld a, LINE_MID
  ldh [rLYC], a
  ret

GameInit:
  ld hl, MeterTiles
  ld de, $8000 + T_METER * 16
  ld bc, MeterTilesEnd - MeterTiles
  call Copy
  ld hl, SceneTiles
  ld de, $8000 + T_SCENE * 16
  ld bc, SceneTilesEnd - SceneTiles
  call Copy
  ld hl, SpriteTiles
  ld de, $8000 + T_DANCER * 16
  ld bc, SpriteTilesEnd - SpriteTiles
  call Copy
  ld hl, Scene
  ld de, BG_MAP
  ld bc, 10 * 32
  call Copy

  ; Panel text, one 20-column line per map row.
  ld hl, PanelText
  ld de, PANEL
  ld b, 8
.line:
  ld c, 20
.char:
  ld a, [hl+]
  ld [de], a
  inc de
  dec c
  jr nz, .char
  ld a, e
  add a, 12
  ld e, a
  dec b
  jr nz, .line

  ld a, %11100100
  ldh [rOBP0], a
  ld a, %11010000
  ldh [rOBP1], a
  ld a, 7
  ldh [rWX], a
  ld a, 80
  ldh [rWY], a
  ld hl, StartNotes
  ld de, wNote
  ld bc, CHANNELS * 2
  call Copy
  ld a, 1
  ld [wBeat], a
  ld [wTempo], a
  ld [wStepTimer], a
  call QueueTempo
  ld c, 0
.row:
  call QueueRow
  ; The queue holds one screen update, so drain it here while the LCD is off.
  push bc
  call FlushQueue
  pop bc
  inc c
  ld a, c
  cp CHANNELS
  jr c, .row

  ld a, $40 ; STAT interrupt on LY = LYC
  ldh [rSTAT], a
  ld a, LINE_NEVER
  ldh [rLYC], a
  ld a, $03
  ldh [rIE], a
  ld a, %11110111
  ldh [hLcdc], a
  ret

GameUpdate:
  call Scroll
  call Input
  call Sequence
  call Decay
  call DrawMeters
  jp DrawSprites

Scroll:
  ld hl, hNear
  inc [hl]
  ldh a, [hFrame]
  and 1
  ret nz
  ld hl, hMid
  inc [hl]
  ldh a, [hFrame]
  and 7
  ret nz
  ld hl, hFar
  inc [hl]
  ret

; --------------------------------------------------------------- input

Input:
  ldh a, [hPressed]
  ld b, a
  or a
  ret z
  ld hl, wSelected
  bit 2, b
  jr z, .down
  dec [hl]
.down:
  bit 3, b
  jr z, .wrap
  inc [hl]
.wrap:
  ld a, [hl]
  and CHANNELS - 1
  ld [hl], a

  bit 7, b
  jr z, .tempo
  ld a, [wBeat]
  xor 1
  ld [wBeat], a
.tempo:
  bit 6, b
  jr z, .note
  ld a, [wTempo]
  inc a
  and 3
  ld [wTempo], a
  push bc
  call QueueTempo
  pop bc

.note:
  ld a, [wSelected]
  ld e, a
  ld d, 0
  ld hl, wNote
  add hl, de
  bit 0, b
  jr z, .lower
  ld a, [hl]
  cp 15
  jr nc, .lower
  inc [hl]
.lower:
  bit 1, b
  jr z, .tone
  ld a, [hl]
  or a
  jr z, .tone
  dec [hl]
.tone:
  bit 5, b
  jr z, .play
  ld hl, wTone
  add hl, de
  ld a, [hl]
  inc a
  and 3
  ld [hl], a
.play:
  ; Changing a note or tone also plays it.
  ld a, b
  and KEY_A | KEY_B | KEY_LEFT | KEY_RIGHT
  ret z
  ld c, e
  push bc
  call QueueRow
  pop bc
  ld hl, wHold
  add hl, de
  ld [hl], HOLD_FRAMES
  ld hl, wNote
  add hl, de
  ld a, [hl]
  ld hl, Scale
  ld e, a
  ld a, c
  cp 3
  jr nz, .lookup
  ld hl, NoisePitch
.lookup:
  add hl, de
  ld b, [hl]
  ; fall through

; Starts note B (an NR43 value for noise) on channel C.
Trigger:
  ld e, c
  ld d, 0
  ld hl, wJump
  add hl, de
  ld [hl], JUMP_FRAMES
  ld hl, wMeter
  add hl, de
  ld [hl], METER_FULL
  ld hl, wTone
  add hl, de
  ld a, [hl]
  ld d, a ; tone
  ld a, c
  or a
  jr z, .pulse1
  dec a
  jr z, .pulse2
  dec a
  jr z, .wave

  ; Noise: tone bit 0 selects the short, metallic pattern, bit 1 a long decay.
  xor a
  ldh [rNR41], a
  ld a, d
  and 2
  add a, $a1
  ldh [rNR42], a
  ld a, d
  and 1
  swap a
  srl a
  or b
  ldh [rNR43], a
  ld a, $80
  ldh [rNR44], a
  ret

.pulse1:
  xor a
  ldh [rNR10], a
  ld a, d
  rrca
  rrca
  ldh [rNR11], a
  ld a, $a2
  ldh [rNR12], a
  ld a, b
  call NotePeriod
  ld a, e
  ldh [rNR13], a
  ld a, d
  or $80
  ldh [rNR14], a
  ret

.pulse2:
  ld a, d
  rrca
  rrca
  ldh [rNR21], a
  ld a, $82
  ldh [rNR22], a
  ld a, b
  call NotePeriod
  ld a, e
  ldh [rNR23], a
  ld a, d
  or $80
  ldh [rNR24], a
  ret

.wave:
  push bc
  ld a, d
  swap a
  ld e, a
  ld d, 0
  ld hl, Waves
  add hl, de
  call LoadWave
  pop bc
  ld a, $80
  ldh [rNR30], a
  ld a, 192
  ldh [rNR31], a
  ld a, $20
  ldh [rNR32], a
  ld a, b
  call NotePeriod
  ld a, e
  ldh [rNR33], a
  ld a, d
  or $c0
  ldh [rNR34], a
  ret

; ---------------------------------------------------------------- beat

Sequence:
  ld hl, wStepTimer
  dec [hl]
  ret nz
  ld a, [wTempo]
  ld e, a
  ld d, 0
  ld hl, TempoFrames
  add hl, de
  ld a, [hl]
  ld [wStepTimer], a
  ld a, [wBeat]
  or a
  ret z
  ld a, [wStep]
  ld e, a
  inc a
  and STEPS - 1
  ld [wStep], a
  ld d, 0
  ld hl, Song
  add hl, de
  ld c, 0
.channel:
  ld a, [hl]
  or a
  jr z, .next
  ld b, a
  push hl
  ld e, c
  ld d, 0
  ld hl, wHold
  add hl, de
  ld a, [hl]
  or a
  jr nz, .held
  push bc
  call Trigger
  pop bc
.held:
  pop hl
.next:
  ld de, STEPS
  add hl, de
  inc c
  ld a, c
  cp CHANNELS
  jr c, .channel
  ret

; Counts wJump, wMeter and wHold down to zero.
Decay:
  ld hl, wJump
  ld b, CHANNELS * 3
.loop:
  ld a, [hl]
  or a
  jr z, .zero
  dec [hl]
.zero:
  inc hl
  dec b
  jr nz, .loop
  ret

; --------------------------------------------------------------- panel

; Map address of channel C's panel row in DE.
RowAddress:
  ld a, c
  swap a
  add a, a
  ld e, a
  ld d, 0
  ld hl, PANEL_ROWS
  add hl, de
  ld d, h
  ld e, l
  ret

; Queues note and tone names of channel C. Keeps DE.
QueueRow:
  push de
  call RowAddress
  ld a, e
  add a, 8
  ld e, a
  push de
  ld e, c
  ld d, 0
  ld hl, wNote
  add hl, de
  ld b, [hl]
  ld hl, wTone
  add hl, de
  ld a, [hl]
  pop de
  push af
  ld a, c
  cp 3
  ld a, b
  jr nz, .pitch
  ; Noise has no pitch names: show "N-" and a hex digit.
  ld a, $4e
  call QueueTile
  inc de
  ld a, $2d
  call QueueTile
  inc de
  ld a, b
  cp 10
  jr c, .digit
  add a, 7
.digit:
  add a, $30
  call QueueTile
  jr .tone
.pitch:
  push de
  ld e, a
  ld d, 0
  ld hl, Scale
  add hl, de
  pop de
  ld a, [hl]
  dec a
  ld b, $32 ; octave digit: note 1 is C2
.octave:
  cp 12
  jr c, .name
  sub 12
  inc b
  jr .octave
.name:
  push de
  add a, a
  ld e, a
  ld d, 0
  ld hl, NoteNames
  add hl, de
  pop de
  ld a, [hl+]
  call QueueTile
  inc de
  ld a, [hl]
  call QueueTile
  inc de
  ld a, b
  call QueueTile
.tone:
  inc de
  inc de
  ; Text = ToneNames + group * 16 + tone * 4; both pulses share group 0.
  ld a, c
  sub 1
  jr nc, .group
  xor a
.group:
  swap a
  ld b, a
  pop af
  add a, a
  add a, a
  add a, b
  push de
  ld e, a
  ld d, 0
  ld hl, ToneNames
  add hl, de
  pop de
  ld b, 4
.letter:
  ld a, [hl+]
  call QueueTile
  inc de
  dec b
  jr nz, .letter
  pop de
  ret

QueueTempo:
  ld a, [wTempo]
  ld e, a
  add a, a
  add a, e
  ld e, a
  ld d, 0
  ld hl, TempoText
  add hl, de
  ld de, PANEL_BPM
  ld b, 3
.digit:
  ld a, [hl+]
  call QueueTile
  inc de
  dec b
  jr nz, .digit
  ret

; Redraws two of the four level meters per frame.
DrawMeters:
  ldh a, [hFrame]
  and 1
  ld c, a
  call .meter
  inc c
  inc c
.meter:
  call RowAddress
  ld a, e
  add a, 17
  ld e, a
  push de
  ld e, c
  ld d, 0
  ld hl, wMeter
  add hl, de
  ld b, [hl]
  pop de
  ld l, 3
.cell:
  ld a, b
  cp 8
  jr c, .partial
  sub 8
  ld b, a
  ld a, 8
  jr .queue
.partial:
  ld b, 0
.queue:
  srl a
  add a, T_METER
  call QueueTile
  inc de
  dec l
  jr nz, .cell
  ret

; ------------------------------------------------------------- sprites

DrawSprites:
  ld hl, wOam
  ld c, 0
.dancer:
  push bc
  push hl
  ld e, c
  ld d, 0
  ld hl, wJump
  add hl, de
  ld e, [hl]
  ld hl, JumpHeight
  add hl, de
  ld b, [hl]
  ld a, FLOOR_Y
  sub b
  ld b, a
  ; Dancers alternate shape by channel; the back pair wears palette 1.
  ld a, c
  and 1
  add a, a
  add a, a
  add a, T_DANCER
  ld d, a
  ld a, e
  or a
  jr nz, .frame
  ldh a, [hFrame]
  and $10
  jr z, .pose
.frame:
  inc d
  inc d
.pose:
  ld e, 0
  ld a, c
  cp 2
  jr c, .place
  ld e, PALETTE_1
.place:
  ; x = 12 + channel * 40
  add a, a
  add a, a
  add a, c
  add a, a
  add a, a
  add a, a
  add a, 12
  ld c, a
  pop hl
  call PutPair
  pop bc
  inc c
  ld a, c
  cp CHANNELS
  jr c, .dancer

  ; A note floats up from each dancer that just played.
  ld de, wJump
  ld c, 32 ; OAM x of the first note
.note:
  ld a, [de]
  inc de
  or a
  jr z, .hidden
  add a, a
  add a, 20
.hidden:
  ld [hl+], a
  rra
  rra
  and 3
  add a, c
  ld [hl+], a
  ld a, T_NOTE
  ld [hl+], a
  xor a
  ld [hl+], a
  ld a, c
  add a, 40
  ld c, a
  cp 32 + CHANNELS * 40
  jr nz, .note

  ld a, [wSelected]
  add a, a
  add a, a
  add a, a
  add a, 96 + 16
  ld [hl+], a
  ; The hand nudges the selected row.
  ldh a, [hFrame]
  and $10
  swap a
  add a, 12
  ld [hl+], a
  ld a, T_CURSOR
  ld [hl+], a
  ld [hl], PALETTE_1
  ret

; ---------------------------------------------------------------- data

; wNote and wTone at power-on
StartNotes:
  db 10, 7, 2, 9
  db 2, 1, 0, 0

; C major pentatonic
Scale:
  db C3, D3, E3, G3, A3, C4, D4, E4, G4, A4, C5, D5, E5, G5, A5, C6
; NR43 values, low to high
NoisePitch:
  db $77, $75, $74, $66, $65, $64, $55, $54, $46, $45, $44, $35, $34, $25, $24, $15

TempoFrames:
  db 10, 8, 6, 5
TempoText:
  db " 90", "112", "150", "180"

; 32 steps for each channel
Song:
  db E5, 0, 0, G5, 0, 0, A5, 0, G5, 0, E5, 0, D5, 0, 0, 0
  db C5, 0, 0, D5, 0, 0, E5, 0, D5, 0, C5, 0, A4, 0, 0, 0
  db C4, 0, E4, 0, G4, 0, E4, 0, C4, 0, E4, 0, G4, 0, E4, 0
  db A3, 0, C4, 0, E4, 0, C4, 0, F3, 0, A3, 0, G3, 0, B3, 0
  db C3, 0, 0, C3, 0, 0, C4, 0, C3, 0, 0, C3, 0, 0, G3, 0
  db A3, 0, 0, A3, 0, 0, E3, 0, F3, 0, 0, F3, G3, 0, G3, 0
  db $65, 0, $15, 0, $44, 0, $15, 0, $65, 0, $15, $65, $44, 0, $15, 0
  db $65, 0, $15, 0, $44, 0, $15, 0, $65, 0, $15, $65, $44, 0, $44, $44

; Height by frames left in the air
JumpHeight:
  db 0, 5, 10, 14, 17, 20, 22, 23, 24, 23, 22, 20, 17, 14, 10, 7, 3

Waves:
  ; sine
  db $89, $bc, $de, $ef, $ff, $ed, $cb, $a9, $76, $43, $21, $10, $00, $12, $34, $56
  ; saw
  db $00, $11, $22, $33, $44, $55, $66, $77, $88, $99, $aa, $bb, $cc, $dd, $ee, $ff
  ; square
  db $ff, $ff, $ff, $ff, $ff, $ff, $ff, $ff, $00, $00, $00, $00, $00, $00, $00, $00
  ; triangle
  db $01, $23, $45, $67, $89, $ab, $cd, $ef, $fe, $dc, $ba, $98, $76, $54, $32, $10

NoteNames:
  db "C-C#D-D#E-F-F#G-G#A-A#B-"
ToneNames:
  db "12% ", "25% ", "50% ", "75% "
  db "SINE", "SAW ", "SQR ", "TRI "
  db "HISS", "BUZZ", "LONG", "ROAR"

PanelText:
  db " SPRITE LAB      BPM"
  db "  VOICE KEY TONE LVL"
  db "  SQR 1             "
  db "  SQR 2             "
  db "  WAVE              "
  db "  NOISE             "
  db "  A:PLAY   B:TONE   "
  db "START:BEAT SEL:TEMPO"

; 32 columns per row; letters are scenery tiles
Scene:
  db "                                "
  db "   abbc              ac         "
  db "            abc            abbc "
  db "  ac                 abc        "
  db "   de        de        de       "
  db "  dffe  de  dffe  de  dffe  de  "
  db " dffffedffedffffedffedffffedffe "
  db "   g         g      g       g   "
  db "   h    i    h  i   h   i   h  i"
  db "jjjjjjjjjjjjjjjjjjjjjjjjjjjjjjjj"

MeterTiles:
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "1111111."
  px "........"
  px "........"
  px "33......"
  px "33......"
  px "33......"
  px "33......"
  px "33......"
  px "1111111."
  px "........"
  px "........"
  px "3333...."
  px "3333...."
  px "3333...."
  px "3333...."
  px "3333...."
  px "1111111."
  px "........"
  px "........"
  px "333333.."
  px "333333.."
  px "333333.."
  px "333333.."
  px "333333.."
  px "1111111."
  px "........"
  px "........"
  px "3333333."
  px "3333333."
  px "3333333."
  px "3333333."
  px "3333333."
  px "1111111."
  px "........"
MeterTilesEnd:

SceneTiles:
  ; a: cloud, left
  px "........"
  px "......11"
  px "....1111"
  px "...11111"
  px ".1111111"
  px "11111111"
  px ".1111111"
  px "........"
  ; b: cloud, middle
  px "...111.."
  px "11111111"
  px "11111111"
  px "11111111"
  px "11111111"
  px "11111111"
  px "11111111"
  px "........"
  ; c: cloud, right
  px "........"
  px "111....."
  px "1111...."
  px "111111.."
  px "1111111."
  px "11111111"
  px "1111111."
  px "........"
  ; d: slope up
  px ".......2"
  px "......21"
  px ".....211"
  px "....2111"
  px "...21111"
  px "..211111"
  px ".2111111"
  px "21111111"
  ; e: slope down, in shade
  px "2......."
  px "22......"
  px "222....."
  px "2222...."
  px "22222..."
  px "222222.."
  px "2222222."
  px "22222222"
  ; f: rock
  px "11111111"
  px "11111111"
  px "11121111"
  px "11111111"
  px "11111111"
  px "11111121"
  px "12111111"
  px "11111111"
  ; g: tree top
  px "..3333.."
  px ".322223."
  px "32212223"
  px "32122223"
  px "32222223"
  px "32222233"
  px ".322233."
  px "..3333.."
  ; h: trunk
  px "...33..."
  px "...33..."
  px "...33..."
  px "...33..."
  px "...33..."
  px "...33..."
  px "..3333.."
  px ".333333."
  ; i: bush
  px "........"
  px "........"
  px "..333..."
  px ".32223.."
  px "3212233."
  px "32222223"
  px "32222223"
  px "33333333"
  ; j: ground
  px "33333333"
  px "22222222"
  px "12221222"
  px "22222222"
  px "22312223"
  px "33333333"
  px "33333333"
  px "33333333"
SceneTilesEnd:

; 8x16 objects; dancers are left halves, mirrored on the right.
SpriteTiles:
  ; cat, standing
  px "..3....."
  px ".323...."
  px ".3223333"
  px ".3211111"
  px "32111111"
  px "32133111"
  px "32133111"
  px "32111113"
  px "32211111"
  px ".3322222"
  px "..333333"
  px ".3211111"
  px "33211111"
  px ".3222222"
  px "..3223.."
  px "..3333.."
  ; cat, arms up
  px "..3....."
  px ".323...."
  px ".3223333"
  px ".3211111"
  px "32111111"
  px "32333111"
  px "32111111"
  px "32111133"
  px "32211113"
  px "33322222"
  px "32333333"
  px ".3211111"
  px "..321111"
  px "..322222"
  px ".3223..."
  px ".333...."
  ; robot, standing
  px ".......3"
  px ".......3"
  px "..333333"
  px ".3222222"
  px ".3211111"
  px ".3213311"
  px ".3213311"
  px ".3211111"
  px ".3211333"
  px ".3222222"
  px "..333333"
  px "33222222"
  px "32321212"
  px "33322222"
  px "...3223."
  px "..33333."
  ; robot, arms up
  px "......33"
  px ".......3"
  px "..333333"
  px ".3222222"
  px ".3211111"
  px ".3213311"
  px ".3211111"
  px ".3211333"
  px ".3211311"
  px "33222222"
  px "32333333"
  px "33322222"
  px "..321212"
  px "..322222"
  px "..3223.."
  px ".33333.."
  ; note
  px "...33333"
  px "...33333"
  px "...3...3"
  px "...3...3"
  px "...3...3"
  px ".333.333"
  px "3333333."
  px ".33..33."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  ; cursor
  px ".1......"
  px ".11....."
  px ".111...."
  px ".1111..."
  px ".111...."
  px ".11....."
  px ".1......"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
SpriteTilesEnd:
