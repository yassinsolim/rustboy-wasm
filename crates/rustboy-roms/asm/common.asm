; Shared runtime. Each game supplies:
;   GameInit    LCD off: load graphics, set hLcdc
;   GameUpdate  once per frame, outside VBlank
;   GameVBlank  inside VBlank: scroll registers and the like
;   Stat        LCD STAT handler (`reti` when unused)

rP1   equ $ff00
rDIV  equ $ff04
rIF   equ $ff0f
rNR10 equ $ff10
rNR11 equ $ff11
rNR12 equ $ff12
rNR13 equ $ff13
rNR14 equ $ff14
rNR21 equ $ff16
rNR22 equ $ff17
rNR23 equ $ff18
rNR24 equ $ff19
rNR30 equ $ff1a
rNR31 equ $ff1b
rNR32 equ $ff1c
rNR33 equ $ff1d
rNR34 equ $ff1e
rNR41 equ $ff20
rNR42 equ $ff21
rNR43 equ $ff22
rNR44 equ $ff23
rNR50 equ $ff24
rNR51 equ $ff25
rNR52 equ $ff26
rWave equ $ff30
rLCDC equ $ff40
rSTAT equ $ff41
rSCY  equ $ff42
rSCX  equ $ff43
rLY   equ $ff44
rLYC  equ $ff45
rDMA  equ $ff46
rBGP  equ $ff47
rOBP0 equ $ff48
rOBP1 equ $ff49
rWY   equ $ff4a
rWX   equ $ff4b
rIE   equ $ffff

KEY_RIGHT  equ $01
KEY_LEFT   equ $02
KEY_UP     equ $04
KEY_DOWN   equ $08
KEY_A      equ $10
KEY_B      equ $20
KEY_SELECT equ $40
KEY_START  equ $80

BG_MAP     equ $9800
WINDOW_MAP equ $9c00
FLIP_X     equ $20
PALETTE_1  equ $10

QUEUE_LIMIT equ 30 * 3

  rsset $c000
wOam         rb 160 ; copied to OAM by DMA every VBlank
  rsset $c100
wQueue       rb 128 ; pending tile writes: address high, low, tile
wMusicOn     rb 1
wMusicTimer  rb 1
wMusicSpeed  rb 1 ; frames per step
wMusicStep   rb 1
wMelody      rb 2 ; 32 note numbers for channel 2, 0 = rest
wBass        rb 2 ; 32 note numbers for channel 3
wScore       rb 3 ; BCD, most significant byte first
wGame        rb 0 ; first free address for the game's own variables

  rsset $ff80
hDma      rb 10 ; DMA routine; only HRAM is usable while it runs
hLcdc     rb 1  ; LCDC value used while the screen is on
hVblank   rb 1
hFrame    rb 1
hKeys     rb 1
hPressed  rb 1
hRandom   rb 2
hQueueLen rb 1
hGame     rb 0

; ------------------------------------------------------------- vectors

  org $0040
  jp VBlank
  org $0048
  jp Stat
  org $0050
  reti
  org $0058
  reti
  org $0060
  reti

  org $0100
  nop
  jp Start

  org $0150

Start:
  di
  ld sp, $e000
.wait:
  ldh a, [rLY]
  cp 144
  jr c, .wait
  xor a
  ldh [rLCDC], a
  ld hl, $c000
  ld bc, $1ffe ; the return address of Clear sits at the top
  call Clear
  ld hl, $8000
  ld bc, $2000
  call Clear
  ld hl, $ff80
  ld bc, $007f
  call Clear

  ld hl, DmaRoutine
  ld de, hDma
  ld bc, 10
  call Copy
  call LoadFont
  ldh a, [rDIV]
  ldh [hRandom], a
  ld a, $5a
  ldh [hRandom + 1], a

  ld a, $80
  ldh [rNR52], a
  ld a, $77
  ldh [rNR50], a
  ld a, $ff
  ldh [rNR51], a
  ld hl, SoftWave
  call LoadWave
  ld a, 1
  ld [wMusicTimer], a

  ld a, $01
  ldh [rIE], a
  call GameInit
  call ScreenOn

Main:
  halt
  nop
  ldh a, [hVblank]
  or a
  jr z, Main
  xor a
  ldh [hVblank], a
  call ReadKeys
  call MusicTick
  call GameUpdate
  jr Main

VBlank:
  push af
  push bc
  push de
  push hl
  call hDma
  call FlushQueue
  call GameVBlank
  ldh a, [hFrame]
  inc a
  ldh [hFrame], a
  ld a, 1
  ldh [hVblank], a
  pop hl
  pop de
  pop bc
  pop af
  reti

; Copied to hDma; ten bytes.
DmaRoutine:
  ld a, high(wOam)
  ldh [rDMA], a
  ld a, 40
.wait:
  dec a
  jr nz, .wait
  ret

; -------------------------------------------------------------- screen

; Turns the LCD off safely so VRAM can be rewritten at leisure.
ScreenOff:
  di
  ldh a, [rLCDC]
  add a, a
  ret nc
.wait:
  ldh a, [rLY]
  cp 144
  jr c, .wait
  xor a
  ldh [rLCDC], a
  ldh [hQueueLen], a
  ret

ScreenOn:
  xor a
  ldh [rIF], a
  ldh [hVblank], a
  ldh a, [hLcdc]
  ldh [rLCDC], a
  ei
  ret

; Zeroes BC bytes at HL.
Clear:
  xor a
; Fills BC bytes at HL with A.
Fill:
  ld d, a
.loop:
  ld a, d
  ld [hl+], a
  dec bc
  ld a, b
  or c
  jr nz, .loop
  ret

; Copies BC bytes from HL to DE.
Copy:
  ld a, [hl+]
  ld [de], a
  inc de
  dec bc
  ld a, b
  or c
  jr nz, Copy
  ret

; Expands the font to tiles $20-$5f so text bytes double as tile numbers.
LoadFont:
  ld hl, Font
  ld de, $8200
  ld c, 64
.glyph:
  ld b, 7
.row:
  ld a, [hl+]
  add a, a
  add a, a
  ld [de], a
  inc de
  ld [de], a
  inc de
  dec b
  jr nz, .row
  xor a
  ld [de], a
  inc de
  ld [de], a
  inc de
  dec c
  jr nz, .glyph
  ret

; Writes the zero-terminated text at HL to VRAM at DE. LCD off only.
Print:
  ld a, [hl+]
  or a
  ret z
  ld [de], a
  inc de
  jr Print

; Queues tile A for VRAM address DE. Keeps BC, DE and HL.
QueueTile:
  push hl
  push bc
  ld b, a
  ldh a, [hQueueLen]
  cp QUEUE_LIMIT
  jr nc, .full
  ld l, a
  ld h, high(wQueue)
  ld [hl], d
  inc l
  ld [hl], e
  inc l
  ld [hl], b
  inc l
  ld a, l
  ldh [hQueueLen], a
.full:
  pop bc
  pop hl
  ret

; Queues the zero-terminated text at HL for DE.
QueueText:
  ld a, [hl+]
  or a
  ret z
  call QueueTile
  inc de
  jr QueueText

; Queues the two BCD digits of A for DE and advances DE past them.
QueueBcd:
  push af
  swap a
  call .digit
  pop af
.digit:
  and $0f
  add a, $30
  call QueueTile
  inc de
  ret

FlushQueue:
  ldh a, [hQueueLen]
  or a
  ret z
  ld b, a
  ld hl, wQueue
.loop:
  ld a, [hl+]
  ld d, a
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld [de], a
  ld a, l
  cp b
  jr nz, .loop
  xor a
  ldh [hQueueLen], a
  ret

; Writes a 16x16 object as two 8x16 sprites at HL: tile D at screen position
; B = y, C = x, and its mirror image to the right. E holds the attributes.
PutPair:
  ld a, b
  add a, 16
  ld [hl+], a
  ld a, c
  add a, 8
  ld [hl+], a
  ld a, d
  ld [hl+], a
  ld a, e
  ld [hl+], a
  ld a, b
  add a, 16
  ld [hl+], a
  ld a, c
  add a, 16
  ld [hl+], a
  ld a, d
  ld [hl+], a
  ld a, e
  xor FLIP_X
  ld [hl+], a
  ret

; --------------------------------------------------------------- input

; hKeys holds the buttons now down, hPressed those that just went down.
ReadKeys:
  ld a, $20
  ldh [rP1], a
  ldh a, [rP1]
  ldh a, [rP1]
  cpl
  and $0f
  ld b, a
  ld a, $10
  ldh [rP1], a
  ldh a, [rP1]
  ldh a, [rP1]
  ldh a, [rP1]
  ldh a, [rP1]
  cpl
  and $0f
  swap a
  or b
  ld b, a
  ldh a, [hKeys]
  xor b
  and b
  ldh [hPressed], a
  ld a, b
  ldh [hKeys], a
  ld a, $30
  ldh [rP1], a
  ret

; 16-bit xorshift; returns the next value in A. Keeps BC, DE and HL.
Random:
  push hl
  ldh a, [hRandom]
  ld l, a
  ldh a, [hRandom + 1]
  ld h, a
  rra
  ld a, l
  rra
  xor h
  ld h, a
  ld a, l
  rra
  ld a, h
  rra
  xor l
  ld l, a
  xor h
  ld h, a
  ldh [hRandom + 1], a
  ld a, l
  ldh [hRandom], a
  pop hl
  ret

; Adds BCD value DE to the score.
AddScore:
  ld hl, wScore + 2
  ld a, [hl]
  add a, e
  daa
  ld [hl-], a
  ld a, [hl]
  adc a, d
  daa
  ld [hl-], a
  ld a, [hl]
  adc a, 0
  daa
  ld [hl], a
  ret

ClearScore:
  xor a
  ld hl, wScore
  ld [hl+], a
  ld [hl+], a
  ld [hl], a
  ret

; Queues the six score digits for DE.
QueueScore:
  ld a, [wScore]
  call QueueBcd
  ld a, [wScore + 1]
  call QueueBcd
  ld a, [wScore + 2]
  jp QueueBcd

; --------------------------------------------------------------- sound

; Writes five bytes at HL to NR10-NR14.
PlayPulse:
  ld c, low(rNR10)
  ld b, 5
  jr PlayRegisters
; Writes four bytes at HL to NR41-NR44.
PlayNoise:
  ld c, low(rNR41)
  ld b, 4
PlayRegisters:
  ld a, [hl+]
  ldh [c], a
  inc c
  dec b
  jr nz, PlayRegisters
  ret

; Copies the 16-byte waveform at HL to wave RAM.
LoadWave:
  xor a
  ldh [rNR30], a
  ld c, low(rWave)
  ld b, 16
  jr PlayRegisters

; Looks up the period of note number A in DE.
NotePeriod:
  dec a
  add a, a
  ld e, a
  ld d, 0
  ld hl, NoteTable
  add hl, de
  ld a, [hl+]
  ld e, a
  ld d, [hl]
  ret

; HL = 32 melody notes, DE = 32 bass notes, A = frames per step.
StartMusic:
  ld [wMusicSpeed], a
  ld a, l
  ld [wMelody], a
  ld a, h
  ld [wMelody + 1], a
  ld a, e
  ld [wBass], a
  ld a, d
  ld [wBass + 1], a
  xor a
  ld [wMusicStep], a
  inc a
  ld [wMusicTimer], a
  ld [wMusicOn], a
  ret

MusicTick:
  ld a, [wMusicOn]
  or a
  ret z
  ld hl, wMusicTimer
  dec [hl]
  ret nz
  ld a, [wMusicSpeed]
  ld [hl], a
  ld a, [wMusicStep]
  ld c, a
  inc a
  and $1f
  ld [wMusicStep], a
  ld b, 0

  ld hl, wMelody
  call .note
  jr z, .bass
  call NotePeriod
  ld a, $80
  ldh [rNR21], a
  ld a, $62
  ldh [rNR22], a
  ld a, e
  ldh [rNR23], a
  ld a, d
  or $80
  ldh [rNR24], a
.bass:
  ld hl, wBass
  call .note
  ret z
  call NotePeriod
  xor a
  ldh [rNR30], a
  ld a, $80
  ldh [rNR30], a
  ld a, 224
  ldh [rNR31], a
  ld a, $20
  ldh [rNR32], a
  ld a, e
  ldh [rNR33], a
  ld a, d
  or $c0
  ldh [rNR34], a
  ret

; Reads step BC of the table that HL points to; Z when it is a rest.
.note:
  ld a, [hl+]
  ld h, [hl]
  ld l, a
  add hl, bc
  ld a, [hl]
  or a
  ret

SoftWave:
  db $02, $46, $8a, $ce, $ff, $fe, $ed, $cb, $a9, $87, $65, $43, $21, $11, $00, $01

; ---------------------------------------------------------------- data

; 5x7 glyphs for ASCII $20-$5f, one byte per row.
Font:
  db $00, $00, $00, $00, $00, $00, $00 ; $20
  db $04, $04, $04, $04, $04, $00, $04 ; $21 !
  db $00, $00, $00, $00, $00, $00, $00 ; $22
  db $00, $00, $00, $00, $00, $00, $00 ; $23
  db $00, $00, $00, $00, $00, $00, $00 ; $24
  db $18, $19, $02, $04, $08, $13, $03 ; $25 %
  db $00, $00, $00, $00, $00, $00, $00 ; $26
  db $04, $04, $00, $00, $00, $00, $00 ; $27 '
  db $02, $04, $08, $08, $08, $04, $02 ; $28 (
  db $08, $04, $02, $02, $02, $04, $08 ; $29 )
  db $00, $00, $00, $00, $00, $00, $00 ; $2a
  db $00, $04, $04, $1f, $04, $04, $00 ; $2b +
  db $00, $00, $00, $00, $0c, $04, $08 ; $2c ,
  db $00, $00, $00, $1f, $00, $00, $00 ; $2d -
  db $00, $00, $00, $00, $00, $0c, $0c ; $2e .
  db $00, $01, $02, $04, $08, $10, $00 ; $2f /
  db $0e, $11, $13, $15, $19, $11, $0e ; $30 0
  db $04, $0c, $04, $04, $04, $04, $0e ; $31 1
  db $0e, $11, $01, $06, $08, $10, $1f ; $32 2
  db $0e, $11, $01, $06, $01, $11, $0e ; $33 3
  db $02, $06, $0a, $12, $1f, $02, $02 ; $34 4
  db $1f, $10, $1e, $01, $01, $11, $0e ; $35 5
  db $0e, $10, $10, $1e, $11, $11, $0e ; $36 6
  db $1f, $01, $02, $04, $08, $08, $08 ; $37 7
  db $0e, $11, $11, $0e, $11, $11, $0e ; $38 8
  db $0e, $11, $11, $0f, $01, $01, $0e ; $39 9
  db $00, $04, $04, $00, $04, $04, $00 ; $3a :
  db $00, $00, $00, $00, $00, $00, $00 ; $3b
  db $00, $00, $00, $00, $00, $00, $00 ; $3c
  db $00, $00, $00, $00, $00, $00, $00 ; $3d
  db $00, $00, $00, $00, $00, $00, $00 ; $3e
  db $0e, $11, $01, $02, $04, $00, $04 ; $3f ?
  db $00, $00, $00, $00, $00, $00, $00 ; $40
  db $0e, $11, $11, $1f, $11, $11, $11 ; $41 A
  db $1e, $11, $11, $1e, $11, $11, $1e ; $42 B
  db $0e, $11, $10, $10, $10, $11, $0e ; $43 C
  db $1e, $11, $11, $11, $11, $11, $1e ; $44 D
  db $1f, $10, $10, $1e, $10, $10, $1f ; $45 E
  db $1f, $10, $10, $1e, $10, $10, $10 ; $46 F
  db $0e, $11, $10, $17, $11, $11, $0e ; $47 G
  db $11, $11, $11, $1f, $11, $11, $11 ; $48 H
  db $0e, $04, $04, $04, $04, $04, $0e ; $49 I
  db $07, $02, $02, $02, $02, $12, $0c ; $4a J
  db $11, $12, $14, $18, $14, $12, $11 ; $4b K
  db $10, $10, $10, $10, $10, $10, $1f ; $4c L
  db $11, $1b, $15, $15, $11, $11, $11 ; $4d M
  db $11, $19, $15, $13, $11, $11, $11 ; $4e N
  db $0e, $11, $11, $11, $11, $11, $0e ; $4f O
  db $1e, $11, $11, $1e, $10, $10, $10 ; $50 P
  db $0e, $11, $11, $11, $15, $12, $0d ; $51 Q
  db $1e, $11, $11, $1e, $14, $12, $11 ; $52 R
  db $0f, $10, $10, $0e, $01, $01, $1e ; $53 S
  db $1f, $04, $04, $04, $04, $04, $04 ; $54 T
  db $11, $11, $11, $11, $11, $11, $0e ; $55 U
  db $11, $11, $11, $11, $11, $0a, $04 ; $56 V
  db $11, $11, $11, $15, $15, $1b, $11 ; $57 W
  db $11, $11, $0a, $04, $0a, $11, $11 ; $58 X
  db $11, $11, $0a, $04, $04, $04, $04 ; $59 Y
  db $1f, $01, $02, $04, $08, $10, $1f ; $5a Z
  db $00, $00, $00, $00, $00, $00, $00 ; $5b
  db $00, $00, $00, $00, $00, $00, $00 ; $5c
  db $00, $00, $00, $00, $00, $00, $00 ; $5d
  db $00, $00, $00, $00, $00, $00, $00 ; $5e
  db $00, $00, $00, $00, $00, $00, $00 ; $5f

; Note numbers C2-B6 and their pulse-channel periods: 2048 - 131072 / Hz.
C2 equ 1
Cs2 equ 2
D2 equ 3
Ds2 equ 4
E2 equ 5
F2 equ 6
Fs2 equ 7
G2 equ 8
Gs2 equ 9
A2 equ 10
As2 equ 11
B2 equ 12
C3 equ 13
Cs3 equ 14
D3 equ 15
Ds3 equ 16
E3 equ 17
F3 equ 18
Fs3 equ 19
G3 equ 20
Gs3 equ 21
A3 equ 22
As3 equ 23
B3 equ 24
C4 equ 25
Cs4 equ 26
D4 equ 27
Ds4 equ 28
E4 equ 29
F4 equ 30
Fs4 equ 31
G4 equ 32
Gs4 equ 33
A4 equ 34
As4 equ 35
B4 equ 36
C5 equ 37
Cs5 equ 38
D5 equ 39
Ds5 equ 40
E5 equ 41
F5 equ 42
Fs5 equ 43
G5 equ 44
Gs5 equ 45
A5 equ 46
As5 equ 47
B5 equ 48
C6 equ 49
Cs6 equ 50
D6 equ 51
Ds6 equ 52
E6 equ 53
F6 equ 54
Fs6 equ 55
G6 equ 56
Gs6 equ 57
A6 equ 58
As6 equ 59
B6 equ 60
NoteTable:
  dw 44, 157, 263, 363, 457, 547, 631, 711, 786, 856, 923, 986
  dw 1046, 1102, 1155, 1205, 1253, 1297, 1339, 1379, 1417, 1452, 1486, 1517
  dw 1547, 1575, 1602, 1627, 1650, 1673, 1694, 1714, 1732, 1750, 1767, 1783
  dw 1798, 1812, 1825, 1837, 1849, 1860, 1871, 1881, 1890, 1899, 1907, 1915
  dw 1923, 1930, 1936, 1943, 1949, 1954, 1959, 1964, 1969, 1974, 1978, 1982
