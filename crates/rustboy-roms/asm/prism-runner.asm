; PRISM RUNNER CGB - endless runner for Game Boy Color. A or Up jumps (hold for
; height), Left/Right move, Start begins. Gems light the letters of PRISM; all
; five start a rush that smashes hazards.
;
; VRAM bank 0 holds text, bank 1 sprites and scenery. The sky gradient and the
; three scroll speeds come from an LYC interrupt every eight lines.

rKEY1  equ $ff4d
rVBK   equ $ff4f
rHDMA1 equ $ff51
rHDMA2 equ $ff52
rHDMA3 equ $ff53
rHDMA4 equ $ff54
rHDMA5 equ $ff55
rBCPS  equ $ff68
rBCPD  equ $ff69
rOCPS  equ $ff6a

BANK_1       equ $08 ; attribute bit
OBJECTS      equ 6
OBJECT_SIZE  equ 5 ; type, x, y, colour, age
OBJECT_X     equ 176 ; where objects appear; x is 16 more than on screen
GROUND_Y     equ 80 ; top of a runner who stands
GROUND_LINE  equ 96
START_SPEED  equ $0140 ; pixels per frame, 8.8
TOP_SPEED_HI equ $02
TOP_SPEED_LO equ $c0
JUMP_SPEED   equ $fc40 ; -3.75
RUSH_FRAMES  equ 240
SAFE_FRAMES  equ 90
ALL_GEMS     equ $1f

GEM   equ 1
SPIKE equ 2
ORB   equ 3
SPARK equ 4

STATE_TITLE equ 0
STATE_PLAY  equ 1
STATE_OVER  equ 2

T_LETTERS equ $80 ; tall title letters, bank 0
T_HEART   equ $24 ; unused glyph `$`
T_TWINKLE equ $2a ; `*`, bank 1

HUD_SCORE   equ WINDOW_MAP + 1
HUD_MESSAGE equ WINDOW_MAP + 8
HUD_HEARTS  equ WINDOW_MAP + 16
HUD_PRISM   equ WINDOW_MAP + 33
HUD_BEST    equ WINDOW_MAP + 45

  rsset wGame
wState    rb 1
wSpeed    rb 2 ; 8.8 pixels per frame
wNear     rb 2 ; scroll positions, 8.8
wMiddle   rb 2
wFar      rb 2
wX        rb 1 ; same origin as the objects
wY        rb 2 ; 8.8
wVelocity rb 2
wGround   rb 1
wLives    rb 1
wSafe     rb 1 ; frames without damage left
wRush     rb 1
wGems     rb 1 ; bit per collected colour
wSpawn    rb 1 ; pixels to the next object
wColor    rb 1 ; last gem colour, 1-5
wEffect   rb 1 ; frames channel 1 belongs to a sound effect
wBest     rb 3
wObjects  rb OBJECTS * OBJECT_SIZE

  rsset hGame
hRow    rb 1 ; eight-line band being drawn
hFar    rb 1
hMiddle rb 1
hNear   rb 1
hStep   rb 1 ; pixels the ground moved this frame
hOam    rb 1
hTemp   rb 1

; ---------------------------------------------------------- interrupts

; Prepares the next band, then applies it in HBlank.
Stat:
  push af
  push bc
  push de
  push hl
  ldh a, [hRow]
  inc a
  ldh [hRow], a
  add a, a
  add a, a
  ld l, a
  ld h, high(Bands)
  ld a, [hl+]
  ld e, a
  ld a, [hl+]
  ld d, a
  ld c, [hl]
  ldh a, [c]
  ld b, a
.wait:
  ldh a, [rSTAT]
  and 3
  jr nz, .wait
  call SkyColor
  ld a, b
  ldh [rSCX], a
  ldh a, [rLYC]
  add a, 8
  cp GROUND_LINE
  jr c, .next
  ld a, 255
.next:
  ldh [rLYC], a
  pop hl
  pop de
  pop bc
  pop af
  reti

; Sets colour 0 of both scenery palettes to DE.
SkyColor:
  ld a, $88
  ldh [rBCPS], a
  ld a, e
  ldh [rBCPD], a
  ld a, d
  ldh [rBCPD], a
  ld a, $90
  ldh [rBCPS], a
  ld a, e
  ldh [rBCPD], a
  ld a, d
  ldh [rBCPD], a
  ret

GameVBlank:
  ld a, [wNear + 1]
  ldh [hNear], a
  ld a, [wMiddle + 1]
  ldh [hMiddle], a
  ld a, [wFar + 1]
  ldh [hFar], a
  ldh [rSCX], a
  xor a
  ldh [hRow], a
  ld a, 7
  ldh [rLYC], a
  ld hl, Bands
  ld a, [hl+]
  ld e, a
  ld d, [hl]
  call SkyColor

  ld a, 1
  ldh [rVBK], a
  ; Light the letters whose gem is collected.
  ld hl, HUD_PRISM
  ld a, [wGems]
  ld b, a
  ld c, 3
.letter:
  xor a
  srl b
  jr nc, .dark
  ld a, c
.dark:
  ld [hl+], a
  inc c
  ld a, c
  cp 8
  jr nz, .letter

  ldh a, [hFrame]
  and $18
  add a, a
  add a, low(Twinkle)
  ld l, a
  ld h, high(Twinkle)
  ld de, $8000 + T_TWINKLE * 16
  ld c, 0
  call VramDma
  xor a
  ldh [rVBK], a
  ret

; General-purpose DMA of C + 1 blocks of 16 bytes from HL to DE.
VramDma:
  ld a, h
  ldh [rHDMA1], a
  ld a, l
  ldh [rHDMA2], a
  ld a, d
  ldh [rHDMA3], a
  ld a, e
  ldh [rHDMA4], a
  ld a, c
  ldh [rHDMA5], a
  ret

; --------------------------------------------------------------- setup

GameInit:
  ; Double speed: the joypad lines must be idle during the switch.
  xor a
  ldh [rIF], a
  ld a, $30
  ldh [rP1], a
  ld a, 1
  ldh [rKEY1], a
  stop

  ld hl, HeartTile
  ld de, $8000 + T_HEART * 16
  ld bc, 16
  call Copy
  call TallLetters
  ld hl, SkyMap
  ld de, BG_MAP
  ld bc, 16 * 32
  call Copy
  ld hl, HudText
  ld de, HUD_PRISM
  call Print

  ld a, 1
  ldh [rVBK], a
  ld hl, $9800
  ld bc, $0800
  call Clear
  ld hl, Tiles
  ld de, $8000
  ld c, 127
  call VramDma
  ld hl, BG_MAP
  ld bc, 7 * 32
  ld a, 1 + BANK_1
  call Fill
  ld bc, 5 * 32
  ld a, 2 + BANK_1
  call Fill
  ld de, BG_MAP + 12 * 32
  call GroundRow
  call GroundRow
  call GroundRow
  call GroundRow
  ; The moon is one tile, flipped three ways.
  ld a, 1 + BANK_1 + $20
  ld [BG_MAP + 32 + 14], a
  ld a, 1 + BANK_1 + $40
  ld [BG_MAP + 64 + 13], a
  ld a, 1 + BANK_1 + $60
  ld [BG_MAP + 64 + 14], a
  xor a
  ldh [rVBK], a

  ld hl, BackgroundPalettes
  ld c, low(rBCPS)
  call LoadPalettes
  ld hl, SpritePalettes
  ld c, low(rOCPS)
  call LoadPalettes

  ld a, 128
  ldh [rWY], a
  ld a, 7
  ldh [rWX], a
  ldh [rLYC], a
  ld a, $40
  ldh [rSTAT], a
  ld a, $03
  ldh [rIE], a
  ld a, %11110111
  ldh [hLcdc], a

  ld a, 56
  ld [wX], a
  ld a, GROUND_Y
  ld [wY + 1], a
  ld a, 1
  ld [wGround], a
  ld [wSpeed + 1], a
  ld hl, HUD_MESSAGE
  ld d, h
  ld e, l
  ld hl, StartText
  call Print
  ld hl, TitleMelody
  ld de, TitleBass
  ld a, 9
  jp StartMusic

; Palettes 3-7 along the road, then back, so that it wraps without a seam.
GroundRow:
  ld hl, GroundAttributes
  ld bc, 32
  jp Copy

; 64 bytes from HL to the palette memory whose index register is C.
LoadPalettes:
  ld a, $80
  ldh [c], a
  inc c
  ld b, 64
.loop:
  ld a, [hl+]
  ldh [c], a
  dec b
  jr nz, .loop
  ret

; Doubles the height of font glyphs for the title: light top, full colour below.
TallLetters:
  ld hl, TitleGlyphs
  ld de, $8000 + T_LETTERS * 16
.letter:
  ld a, [hl+]
  or a
  ret z
  push hl
  swap a
  ld l, a
  and $0f
  or $80
  ld h, a
  ld a, l
  and $f0
  ld l, a
  ld b, 8
.row:
  ld a, [hl+]
  inc hl
  ld c, a
  call .line
  call .line
  dec b
  jr nz, .row
  pop hl
  jr .letter
.line:
  ld a, b
  cp 6
  jr c, .low
  ld a, c
  ld [de], a
  inc de
  xor a
  ld [de], a
  inc de
  ret
.low:
  xor a
  ld [de], a
  inc de
  ld a, c
  ld [de], a
  inc de
  ret

; ---------------------------------------------------------------- game

GameUpdate:
  call BandMusic
  call Random
  ld hl, wOam
  ld bc, 160
  call Clear
  ld a, [wState]
  cp STATE_PLAY
  jp z, Play
  cp STATE_OVER
  jr z, Over

  call Scroll
  call DrawRunner
  call DrawTitle
  ldh a, [hPressed]
  and KEY_START + KEY_A
  ret z
  jr StartGame

Over:
  call DrawObjects
  ldh a, [hPressed]
  and KEY_START
  ret z

StartGame:
  call ClearScore
  ld hl, wObjects
  ld bc, OBJECTS * OBJECT_SIZE
  call Clear
  xor a
  ld [wGems], a
  ld [wRush], a
  ld [wSafe], a
  ld [wY], a
  ld a, GROUND_Y
  ld [wY + 1], a
  ld a, 56
  ld [wX], a
  ld a, 1
  ld [wGround], a
  ld [wState], a
  ld a, 3
  ld [wLives], a
  ld a, 40
  ld [wSpawn], a
  ld hl, wSpeed
  ld [hl], low(START_SPEED)
  inc hl
  ld [hl], high(START_SPEED)
  ld hl, BlankText
  ld de, HUD_MESSAGE
  call QueueText
  call ShowHearts
  ld de, HUD_SCORE
  call QueueScore
  ld hl, PlayMelody
  ld de, PlayBass
  ld a, 7
  jp StartMusic

Play:
  call Scroll
  ; Speed up every eighth frame.
  ldh a, [hFrame]
  and 7
  jr nz, .timers
  ld hl, wSpeed + 1
  ld a, [hl-]
  cp TOP_SPEED_HI
  jr c, .faster
  ld a, [hl]
  cp TOP_SPEED_LO
  jr nc, .timers
.faster:
  inc [hl]
  jr nz, .timers
  inc hl
  inc [hl]
.timers:
  ld hl, wSafe
  ld a, [hl]
  or a
  jr z, .rush
  dec [hl]
.rush:
  ld hl, wRush
  ld a, [hl]
  or a
  jr z, .move
  dec [hl]
  jr nz, .move
  xor a
  ld [wGems], a
.move:
  call MoveRunner
  call MoveObjects
  ld a, [wState]
  cp STATE_PLAY
  jr nz, .draw
  call Spawn
.draw:
  call DrawRunner
  jp DrawObjects

; Moves the three layers; hStep receives the whole pixels of the nearest.
Scroll:
  ld hl, wSpeed
  ld a, [hl+]
  ld e, a
  ld d, [hl]
  ld a, [wNear + 1]
  ld b, a
  ld hl, wNear
  call AddWord
  ld a, [wNear + 1]
  sub a, b
  ldh [hStep], a
  srl d
  rr e
  ld hl, wMiddle
  call AddWord
  srl d
  rr e
  srl d
  rr e
  ld hl, wFar
; Adds DE to the little-endian word at HL.
AddWord:
  ld a, [hl]
  add a, e
  ld [hl+], a
  ld a, [hl]
  adc a, d
  ld [hl], a
  ret

MoveRunner:
  ldh a, [hKeys]
  ld b, a
  ld hl, wX
  bit 0, b
  jr z, .left
  ld a, [hl]
  cp 136
  jr nc, .left
  inc [hl]
  inc [hl]
.left:
  bit 1, b
  jr z, .jump
  ld a, [hl]
  cp 26
  jr c, .jump
  dec [hl]
  dec [hl]
.jump:
  ld a, [wGround]
  or a
  jr z, .air
  ldh a, [hPressed]
  and KEY_A + KEY_UP
  ret z
  xor a
  ld [wGround], a
  ld hl, wVelocity
  ld [hl], low(JUMP_SPEED)
  inc hl
  ld [hl], high(JUMP_SPEED)
  ld a, 8
  ld hl, JumpSound
  jp PlayEffect

.air:
  ld de, $0040 ; falling
  ld a, [wVelocity + 1]
  bit 7, a
  jr z, .gravity
  ld de, $0090 ; rising, button released
  ld a, b
  and KEY_A + KEY_UP
  jr z, .gravity
  ld de, $0028 ; rising, button held
.gravity:
  ld hl, wVelocity
  call AddWord
  ld hl, wVelocity
  ld a, [hl+]
  ld e, a
  ld d, [hl]
  ld hl, wY
  call AddWord
  cp GROUND_Y
  ret c
  xor a
  ld [wY], a
  ld a, GROUND_Y
  ld [wY + 1], a
  ld a, 1
  ld [wGround], a
  ret

MoveObjects:
  ld hl, wObjects
  ld b, OBJECTS
.object:
  push bc
  push hl
  ld a, [hl+]
  or a
  jr z, .next
  ldh a, [hStep]
  ld c, a
  ld a, [hl]
  sub a, c
  jr c, .remove
  ld [hl], a
  call Touch
  jr .next
.remove:
  dec hl
  ld [hl], 0
.next:
  pop hl
  ld de, OBJECT_SIZE
  add hl, de
  pop bc
  dec b
  jr nz, .object
  ret

; Lets the runner meet the object whose x HL points to.
Touch:
  ld a, [wX]
  sub a, [hl]
  jr nc, .right
  cpl
  inc a
.right:
  cp 11
  ret nc
  inc hl
  ld a, [wY + 1]
  sub a, [hl]
  jr nc, .below
  cpl
  inc a
.below:
  cp 12
  ret nc
  dec hl
  dec hl
  ld a, [hl]
  cp SPARK
  ret z
  cp GEM
  jr z, .gem
  ld a, [wRush]
  or a
  jr nz, .smash
  ld a, [wSafe]
  or a
  ret nz
  ld a, SAFE_FRAMES
  ld [wSafe], a
  ld hl, CrashSound
  call PlayNoise
  ld hl, wLives
  dec [hl]
  call ShowHearts
  ld a, [wLives]
  or a
  ret nz
  jp GameOver

.smash:
  call ToSpark
  ld hl, SmashSound
  call PlayNoise
  ld de, $0100
  jr Award

.gem:
  call ToSpark
  inc hl
  inc hl
  inc hl
  ld a, [hl]
  ld d, a
  ; One note of a pentatonic scale per colour.
  ld hl, GemSounds - 5
  ld bc, 5
.note:
  add hl, bc
  dec a
  jr nz, .note
  push de
  ld a, 12
  call PlayEffect
  pop de
  ld a, [wRush]
  or a
  jr nz, .points
  ld a, 1
.bit:
  dec d
  jr z, .collect
  add a, a
  jr .bit
.collect:
  ld hl, wGems
  or [hl]
  ld [hl], a
  cp ALL_GEMS
  jr nz, .points
  ld a, RUSH_FRAMES
  ld [wRush], a
  ld hl, RushSound
  ld a, 40
  call PlayEffect
  ld de, $0500
  jr Award
.points:
  ld de, $0050

; Adds BCD value DE to the score and shows it.
Award:
  call AddScore
  ld de, HUD_SCORE
  jp QueueScore

; Turns the object at HL into a spark. Keeps HL.
ToSpark:
  ld [hl], SPARK
  push hl
  ld de, 4
  add hl, de
  ld [hl], 16
  pop hl
  ret

GameOver:
  ld a, STATE_OVER
  ld [wState], a
  xor a
  ld [wMusicOn], a
  ldh [rNR30], a
  ld hl, OverText
  ld de, HUD_MESSAGE
  call QueueText
  ; Keep the better score, comparing from the most significant byte.
  ld hl, wScore
  ld de, wBest
  ld b, 3
.compare:
  ld a, [de]
  cp [hl]
  jr c, .record
  ret nz
  inc hl
  inc de
  dec b
  jr nz, .compare
  ret
.record:
  ld hl, wScore
  ld de, wBest
  ld bc, 3
  call Copy
  ld de, HUD_BEST
  jp QueueScore

; Shows the lives as hearts.
ShowHearts:
  ld de, HUD_HEARTS
  ld a, [wLives]
  ld b, a
  ld c, 3
.heart:
  ld a, b
  or a
  ld a, $20
  jr z, .show
  dec b
  ld a, T_HEART
.show:
  call QueueTile
  inc de
  dec c
  jr nz, .heart
  ret

; Counts down to the next object and adds it at the right edge.
Spawn:
  ld hl, wSpawn
  ldh a, [hStep]
  ld b, a
  ld a, [hl]
  sub a, b
  ld [hl], a
  ret nc
  call Random
  and $1f
  add a, 72
  ld [hl], a
  call Random
  and $07
  cp 3
  jr c, .low
  jr z, .high
  cp 6
  jr z, .orb
  cp 7
  jr nz, .spike
  ld c, 40 ; a gem right above a spike
  call AddGem
.spike:
  ld b, SPIKE
  ld c, GROUND_Y
  ld d, 7
  jr AddObject
.orb:
  ld b, ORB
  ld c, 50
  ld d, 7
  jr AddObject
.low:
  ld c, GROUND_Y - 4
  jr AddGem
.high:
  ld c, 48

; Adds a gem of the next colour at height C.
AddGem:
  ld hl, wColor
  ld a, [hl]
  inc a
  cp 6
  jr c, .set
  ld a, 1
.set:
  ld [hl], a
  ld d, a
  ld b, GEM
; Adds an object of type B at height C in colour D, if a slot is free.
AddObject:
  ld hl, wObjects
  ld e, OBJECTS
.find:
  ld a, [hl]
  or a
  jr z, .free
  ld a, l
  add a, OBJECT_SIZE
  ld l, a
  dec e
  jr nz, .find
  ret
.free:
  ld a, b
  ld [hl+], a
  ld a, OBJECT_X
  ld [hl+], a
  ld a, c
  ld [hl+], a
  ld [hl], d
  ret

; ------------------------------------------------------------- drawing

; The runner uses sprites 0 and 1.
DrawRunner:
  ld a, [wSafe]
  and 4
  ret nz ; blink after a hit
  ld a, [wGround]
  or a
  ld d, 8
  jr z, .palette
  ldh a, [hFrame]
  rra
  and 4
  ld d, a
.palette:
  ld e, BANK_1
  ld a, [wRush]
  or a
  jr z, .draw
  rra
  rra
  and 3
  add a, BANK_1 + 1
  ld e, a
.draw:
  ld hl, wOam
  ld a, [wX]
  sub a, 8
  ld c, a
  call .half
  ld a, c
  add a, 8
  ld c, a
  inc d
  inc d
.half:
  ld a, [wY + 1]
  add a, 16
  ld [hl+], a
  ld a, c
  ld [hl+], a
  ld a, d
  ld [hl+], a
  ld a, e
  ld [hl+], a
  ret

DrawObjects:
  ld a, low(wOam) + 8
  ldh [hOam], a
  ld hl, wObjects
  ld b, OBJECTS
.object:
  push bc
  push hl
  ld a, [hl+]
  or a
  jr z, .next
  ld b, a
  ld a, [hl+]
  sub a, 16
  ld c, a
  ld a, [hl+]
  ldh [hTemp], a
  ld a, [hl+]
  add a, BANK_1
  ld e, a
  ld a, b
  cp SPARK
  jr nz, .tile
  dec [hl]
  jr nz, .tile
  pop hl
  ld [hl], 0
  push hl
.tile:
  ldh a, [hFrame]
  rra
  rra
  rra
  and 1
  add a, b
  add a, b
  add a, low(ObjectTiles)
  ld l, a
  ld h, high(ObjectTiles)
  ld d, [hl]
  ldh a, [hTemp]
  ld b, a
  ldh a, [hOam]
  ld l, a
  ld h, high(wOam)
  call PutPair
  ld a, l
  ldh [hOam], a
.next:
  pop hl
  ld de, OBJECT_SIZE
  add hl, de
  pop bc
  dec b
  jr nz, .object
  ret

; Two lines of bobbing letters from sprite 2 on.
DrawTitle:
  ld hl, TitleLetters
  ld de, wOam + 8
  ld b, 11
.letter:
  push hl
  ldh a, [hFrame]
  rra
  rra
  add a, b
  and $0f
  add a, low(Bob)
  ld l, a
  ld h, high(Bob)
  ld c, [hl]
  pop hl
  ld a, [hl+]
  add a, c
  ld [de], a
  inc e
  ld a, [hl+]
  ld [de], a
  inc e
  ld a, [hl+]
  ld [de], a
  inc e
  ld a, [hl+]
  ld [de], a
  inc e
  dec b
  jr nz, .letter
  ret

; --------------------------------------------------------------- sound

; Plays the five register values at HL on channel 1 and keeps the arpeggio
; off it for A frames.
PlayEffect:
  ld [wEffect], a
  jp PlayPulse

; Adds drums and an arpeggio to the shared melody and bass.
BandMusic:
  ld hl, wEffect
  ld a, [hl]
  or a
  jr z, .music
  dec [hl]
.music:
  ld a, [wMusicOn]
  or a
  ret z
  ; The timer has just been reloaded when a step begins.
  ld hl, wMusicTimer
  ld a, [wMusicSpeed]
  cp [hl]
  ret nz
  ld a, [wMusicStep]
  dec a
  and $1f
  ld c, a
  ld b, 0
  push bc
  ld hl, Drums
  add hl, bc
  ld a, [hl]
  or a
  jr z, .arpeggio
  add a, a
  add a, a
  ld c, a
  ld hl, DrumSounds - 4
  add hl, bc
  call PlayNoise
.arpeggio:
  pop bc
  ld a, [wEffect]
  or a
  ret nz
  ld hl, Arpeggio
  add hl, bc
  ld a, [hl]
  call NotePeriod
  xor a
  ldh [rNR10], a
  ld a, $40
  ldh [rNR11], a
  ld a, $41
  ldh [rNR12], a
  ld a, e
  ldh [rNR13], a
  ld a, d
  or $80
  ldh [rNR14], a
  ret

JumpSound:
  db $16, $80, $82, $00, $85
RushSound:
  db $27, $80, $f5, $00, $86
GemSounds: ; C6 D6 E6 G6 A6
  db $00, $80, $a1, $83, $87
  db $00, $80, $a1, $90, $87
  db $00, $80, $a1, $9d, $87
  db $00, $80, $a1, $ac, $87
  db $00, $80, $a1, $b6, $87
CrashSound:
  db $00, $f3, $62, $80
SmashSound:
  db $00, $c1, $41, $80
DrumSounds:
  db $00, $31, $11, $80 ; hat
  db $00, $a1, $63, $80 ; kick
  db $00, $81, $43, $80 ; snare
Drums:
  db 2, 0, 1, 0, 3, 0, 1, 0, 2, 0, 1, 2, 3, 0, 1, 1
  db 2, 0, 1, 0, 3, 0, 1, 0, 2, 0, 1, 2, 3, 0, 3, 3

; A minor, F, C, G: eight steps each.
Arpeggio:
  db A3, C4, E4, A4, E4, C4, E4, C4, F3, A3, C4, F4, C4, A3, C4, A3
  db G3, C4, E4, G4, E4, C4, E4, C4, G3, B3, D4, G4, D4, B3, D4, B3
PlayMelody:
  db A4, 0, C5, E5, 0, D5, C5, 0, A4, 0, C5, F5, 0, E5, C5, 0
  db G4, 0, C5, E5, 0, G5, E5, 0, D5, 0, B4, D5, 0, G5, D5, B4
PlayBass:
  db A2, 0, A2, A3, 0, A2, A3, 0, F2, 0, F2, F3, 0, F2, F3, 0
  db C3, 0, C3, G3, 0, C3, G3, 0, G2, 0, G2, G3, 0, G2, B2, 0
TitleMelody:
  db E5, 0, 0, 0, C5, 0, D5, 0, C5, 0, 0, 0, A4, 0, 0, 0
  db G4, 0, 0, 0, C5, 0, E5, 0, D5, 0, 0, 0, B4, 0, 0, 0
TitleBass:
  db A2, 0, 0, 0, A2, 0, 0, 0, F2, 0, 0, 0, F2, 0, 0, 0
  db C3, 0, 0, 0, C3, 0, 0, 0, G2, 0, 0, 0, G2, 0, 0, 0

; ---------------------------------------------------------------- data

StartText:
  db "PRESS START", 0
OverText:
  db "GAME OVER  ", 0
BlankText:
  db "        ", 0
HudText:
  db "PRISM    HI 000000 ", 0
TitleGlyphs:
  db "PRISMUNE", 0
; y, x, tile, palette per letter
TitleLetters:
  db 32, 58, T_LETTERS + 0, 1 ; P
  db 32, 70, T_LETTERS + 2, 2 ; R
  db 32, 82, T_LETTERS + 4, 3 ; I
  db 32, 94, T_LETTERS + 6, 4 ; S
  db 32, 106, T_LETTERS + 8, 5 ; M
  db 52, 48, T_LETTERS + 2, 1 ; R
  db 52, 60, T_LETTERS + 10, 2 ; U
  db 52, 72, T_LETTERS + 12, 3 ; N
  db 52, 84, T_LETTERS + 12, 4 ; N
  db 52, 96, T_LETTERS + 14, 5 ; E
  db 52, 108, T_LETTERS + 2, 1 ; R
GroundAttributes:
  db BANK_1 + 3, BANK_1 + 3, BANK_1 + 3, BANK_1 + 3
  db BANK_1 + 4, BANK_1 + 4, BANK_1 + 4, BANK_1 + 4
  db BANK_1 + 5, BANK_1 + 5, BANK_1 + 5, BANK_1 + 5
  db BANK_1 + 6, BANK_1 + 6, BANK_1 + 6, BANK_1 + 6
  db BANK_1 + 7, BANK_1 + 7, BANK_1 + 7, BANK_1 + 7
  db BANK_1 + 6, BANK_1 + 6, BANK_1 + 6, BANK_1 + 6
  db BANK_1 + 5, BANK_1 + 5, BANK_1 + 5, BANK_1 + 5
  db BANK_1 + 4, BANK_1 + 4, BANK_1 + 4, BANK_1 + 4

; Each character is a tile of bank 1.
SkyMap:
  db "   .        *          .        "
  db "      *      MM     .       *   "
  db "  .          MM  .        .     "
  db " *     .            *        .  "
  db "           .    .         *     "
  db "    *                .          "
  db "        .      *           .    "
  db "  lr                lr          "
  db "  ms         lr     ms          "
  db " ladr    lr  ms    ladr    lr   "
  db " mads lr ms ladr   mads lr ms lr"
  db "laaddrmsladrmadslrlaaddrmsladrms"
  db "TTTTTTTTTTTTTTTTTTTTTTTTTTTTTTTT"
  db "BCBCBCBCBCBCBCBCBCBCBCBCBCBCBCBC"
  db "CBCBCBCBCBCBCBCBCBCBCBCBCBCBCBCB"
  db "BCBCBCBCBCBCBCBCBCBCBCBCBCBCBCBC"

BackgroundPalettes:
  dw $1421, $28ff, $4129, $7fff ; HUD
  dw $0000, $4cad, $69d4, $6bff ; far sky
  dw $0000, $79f9, $60ef, $3847 ; crystal peaks
  dw $52df, $253f, $1874, $1009 ; red road
  dw $53ff, $131f, $05b6, $00aa ; yellow road
  dw $53f6, $2b68, $2222, $14e0 ; green road
  dw $7fb4, $7e66, $6123, $2c61 ; blue road
  dw $7efe, $7d77, $588d, $2c25 ; violet road
SpritePalettes:
  dw $0000, $539f, $7304, $2862 ; runner
  dw $0000, $631f, $20bf, $100d ; red
  dw $0000, $63ff, $0f3f, $010e ; yellow
  dw $0000, $63f9, $27a6, $1560 ; green
  dw $0000, $7fd8, $7e25, $3c81 ; blue
  dw $0000, $7f3e, $7d17, $3c28 ; violet
  dw $0000, $7fff, $5294, $14a5 ; spare
  dw $0000, $7fdf, $489f, $1c07 ; hazards
HeartTile:
  px "........"
  px ".11.11.."
  px "1311111."
  px "1111111."
  px ".11111.."
  px "..111..."
  px "...1...."
  px "........"

  org $3e00
; Per band of eight lines: sky colour, scroll register, padding.
Bands:
  dw $2823
  db low(hFar), 0
  dw $3445
  db low(hFar), 0
  dw $3c48
  db low(hFar), 0
  dw $446b
  db low(hFar), 0
  dw $488f
  db low(hFar), 0
  dw $48b4
  db low(hFar), 0
  dw $44f8
  db low(hFar), 0
  dw $3d5c
  db low(hMiddle), 0
  dw $35de
  db low(hMiddle), 0
  dw $2a3f
  db low(hMiddle), 0
  dw $2ebf
  db low(hMiddle), 0
  dw $373f
  db low(hMiddle), 0
  dw $373f
  db low(hNear), 0

  org $3f00
Bob:
  db 0, 1, 2, 3, 4, 5, 5, 6, 6, 6, 5, 5, 4, 3, 2, 1
; Two animation frames per object type; type 0 is unused.
ObjectTiles:
  db 0, 0, $0c, $0e, $10, $10, $12, $14, $16, $18

  org $3f40
Twinkle:
  px "........"
  px "........"
  px "........"
  px "...2...."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "...1...."
  px "..131..."
  px "...1...."
  px "........"
  px "........"
  px "........"
  px "........"
  px "...1...."
  px "...2...."
  px ".12321.."
  px "...2...."
  px "...1...."
  px "........"
  px "........"
  px "........"
  px "........"
  px "...1...."
  px "..131..."
  px "...1...."
  px "........"
  px "........"
  px "........"

; The 128 tiles of bank 1; DMA needs the 16-byte alignment.
  org $4000
Tiles:
; Runner, first stride: tile $00
  px "......33"
  px "....3322"
  px "...32222"
  px "...32221"
  px "..332221"
  px ".3.32221"
  px "...32221"
  px "....3222"
  px ".3333322"
  px "31111322"
  px ".3333122"
  px "....3122"
  px "....3222"
  px "...32233"
  px "..3223.."
  px "..333..."
  px "33......"
  px "2233...."
  px "22223..."
  px "11113..."
  px "31313..."
  px "31313..."
  px "11113..."
  px "2223...."
  px "223....."
  px "22333..."
  px "2223113."
  px "222333.."
  px "2223...."
  px "3223...."
  px "3223...."
  px ".3333..."
; Runner, second stride: tile $04
  px "......33"
  px "....3322"
  px "...32222"
  px "...32221"
  px "..332221"
  px ".3.32221"
  px "...32221"
  px "....3222"
  px ".3333322"
  px "31111322"
  px ".3333122"
  px "....3122"
  px "....3222"
  px ".....322"
  px ".....323"
  px ".....333"
  px "33......"
  px "2233...."
  px "22223..."
  px "11113..."
  px "31313..."
  px "31313..."
  px "11113..."
  px "2223...."
  px "223....."
  px "22333..."
  px "2223113."
  px "222333.."
  px "2223...."
  px "223....."
  px "223....."
  px "3333...."
; Runner, in the air: tile $08
  px "......33"
  px "....3322"
  px "...32222"
  px "...32221"
  px ".3.32221"
  px "3.332221"
  px "...32221"
  px ".333.322"
  px "31113322"
  px ".3333222"
  px "...31222"
  px "..332222"
  px ".3222333"
  px ".32233.."
  px "..333..."
  px "........"
  px "33......"
  px "2233...."
  px "22223..."
  px "11113..."
  px "31313..."
  px "31313..."
  px "11113..."
  px "222333.."
  px "22231113"
  px "22223333"
  px "22223..."
  px "2222233."
  px "33222223"
  px ".3322233"
  px "...333.."
  px "........"
; Gem, left half: tile $0c
  px "........"
  px "........"
  px ".....333"
  px "....3111"
  px "...31112"
  px "..311122"
  px ".3111222"
  px ".3333333"
  px ".3222222"
  px "..322222"
  px "...32222"
  px "....3222"
  px ".....322"
  px "......32"
  px ".......3"
  px "........"
; Gem, turned: tile $0e
  px "........"
  px "........"
  px "......33"
  px "......31"
  px ".....311"
  px ".....312"
  px "....3112"
  px "....3333"
  px "....3222"
  px ".....322"
  px ".....322"
  px "......32"
  px "......32"
  px ".......3"
  px "........"
  px "........"
; Spike, left half: tile $10
  px ".......3"
  px ".......3"
  px "......31"
  px "......31"
  px ".....311"
  px ".....312"
  px "....3112"
  px "....3122"
  px "...31122"
  px "...31122"
  px "..311222"
  px ".3311222"
  px "31131222"
  px "31231122"
  px "32231122"
  px "33333333"
; Orb, left half: tile $12
  px ".......3"
  px ".......3"
  px "...3...1"
  px "...23333"
  px "....3222"
  px "..332222"
  px "..322112"
  px ".3221331"
  px ".3221331"
  px "..322112"
  px "..332222"
  px "....3222"
  px "...23333"
  px "...3...1"
  px ".......3"
  px ".......3"
; Orb, spikes out: tile $14
  px "........"
  px ".......3"
  px "..3....1"
  px "..123333"
  px "...32222"
  px "..322222"
  px "..322112"
  px "33221331"
  px "33221331"
  px "..322112"
  px "..322222"
  px "...32222"
  px "..123333"
  px "..3....1"
  px ".......3"
  px "........"
; Spark, left half: tile $16
  px "........"
  px "........"
  px "........"
  px "........"
  px ".......1"
  px "....1..1"
  px ".....1.2"
  px "......12"
  px "...1122."
  px "......12"
  px ".....1.2"
  px "....1..1"
  px ".......1"
  px "........"
  px "........"
  px "........"
; Spark, fading: tile $18
  px "........"
  px ".......1"
  px "..1....."
  px "...2...."
  px "........"
  px ".......1"
  px "........"
  px ".1......"
  px ".......2"
  px "........"
  px ".......1"
  px "...2...."
  px "..1....."
  px ".......1"
  px "........"
  px "........"
  org Tiles + $2a * 16 ; `*`
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  org Tiles + $2e * 16 ; `.`
  px "........"
  px "........"
  px "...2...."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  org Tiles + $42 * 16 ; `B`
  px "33333333"
  px "21111123"
  px "21222123"
  px "2121.123"
  px "21211123"
  px "21222223"
  px "22222223"
  px "33333333"
  org Tiles + $43 * 16 ; `C`
  px "33333333"
  px "22222223"
  px "22211223"
  px "221..123"
  px "22111123"
  px "22211223"
  px "22222223"
  px "33333333"
  org Tiles + $4d * 16 ; `M`
  px ".....333"
  px "...33333"
  px "..333333"
  px ".3333333"
  px ".3333322"
  px "33333322"
  px "33333332"
  px "33333333"
  org Tiles + $54 * 16 ; `T`
  px "........"
  px "11111111"
  px "1..11..1"
  px "11111111"
  px "22222222"
  px "21122112"
  px "22222222"
  px "33333333"
  org Tiles + $61 * 16 ; `a`
  px "11111111"
  px "11111111"
  px "11111112"
  px "11111122"
  px "11111112"
  px "11111111"
  px "11111111"
  px "11111111"
  org Tiles + $64 * 16 ; `d`
  px "22222222"
  px "22222222"
  px "22222223"
  px "22222233"
  px "22222223"
  px "22222222"
  px "22222222"
  px "22222222"
  org Tiles + $6c * 16 ; `l`
  px ".......1"
  px ".......1"
  px "......11"
  px "......11"
  px ".....111"
  px ".....111"
  px "....1111"
  px "....1111"
  org Tiles + $6d * 16 ; `m`
  px "...11111"
  px "...11111"
  px "..111111"
  px "..111111"
  px ".1111111"
  px ".1111111"
  px "11111111"
  px "11111111"
  org Tiles + $72 * 16 ; `r`
  px "3......."
  px "3......."
  px "23......"
  px "23......"
  px "223....."
  px "223....."
  px "2223...."
  px "2223...."
  org Tiles + $73 * 16 ; `s`
  px "22223..."
  px "22223..."
  px "222223.."
  px "222223.."
  px "2222223."
  px "2222223."
  px "22222223"
  px "22222223"
