; BRICK BLITZ - paddle and ball. Left/Right move (B = faster), A launches.

BRICK_COLUMNS equ 9
BRICK_ROWS   equ 6
BRICKS       equ BRICK_COLUMNS * BRICK_ROWS
BRICK_TOP    equ 24 ; first brick row in pixels
FIELD_LEFT   equ 8
FIELD_RIGHT  equ 152
FIELD_TOP    equ 16
PADDLE_Y     equ 132
PADDLE_WIDTH equ 24
BALL_SIZE    equ 6
SHARDS       equ 6
SHARD_LIFE   equ 18

STATE_TITLE  equ 0
STATE_PLAY   equ 1
STATE_OVER   equ 2

T_PILLAR     equ $01
T_BEAM       equ $02
T_BRICK      equ $03 ; kinds 1-3, left and right tile each
T_BACK       equ $09 ; backdrop tiles, 2x2
T_PADDLE     equ $60 ; left, middle, right
T_BALL       equ $63
T_SHARD      equ $64

HUD_SCORE    equ BG_MAP
HUD_LEVEL    equ BG_MAP + 11
HUD_BALLS    equ BG_MAP + 19

OAM_BALL     equ wOam
OAM_PADDLE   equ wOam + 4
OAM_SHARDS   equ wOam + 16

  rsset wGame
wState       rb 1
wPaddleX     rb 1
wStuck       rb 1 ; ball rides on the paddle
wBallX       rb 2 ; 8.8 fixed point, fraction first
wBallY       rb 2
wSpeedX      rb 2 ; signed 8.8, fraction first
wSpeedY      rb 2
wTempo       rb 1 ; chance in 256 of a second ball step per frame
wTempoSum    rb 1
wBalls       rb 1
wLevel       rb 1 ; BCD
wLayout      rb 1
wLeft        rb 1 ; bricks left
wCombo       rb 1 ; bricks since the last paddle hit, 0-9
wNextShard   rb 1
wBricks      rb BRICKS
wShards      rb SHARDS * 3 ; life, y, x

Stat:
  reti

GameVBlank:
  ret

GameInit:
  ld hl, BgTiles
  ld de, $8010
  ld bc, BgTilesEnd - BgTiles
  call Copy
  ld hl, SpriteTiles
  ld de, $8000 + T_PADDLE * 16
  ld bc, SpriteTilesEnd - SpriteTiles
  call Copy
  ld a, %11100100
  ldh [rBGP], a
  ldh [rOBP0], a
  ld a, %10010011
  ldh [hLcdc], a
  ld hl, Melody
  ld de, Bass
  ld a, 8
  call StartMusic

; --------------------------------------------------------------- title

ShowTitle:
  call ScreenOff
  xor a
  ld [wState], a
  ld [wLayout], a
  call ClearOam
  call DrawField
  call FillBricks
  ld hl, TextTitle
  ld de, BG_MAP + 11 * 32 + 4
  call Print
  ld hl, TextStart
  ld de, BG_MAP + 14 * 32 + 4
  jp Print

UpdateTitle:
  ldh a, [hFrame]
  and $1f
  jr nz, .input
  ld hl, TextStart
  ldh a, [hFrame]
  and $20
  jr z, .blink
  ld hl, TextBlank
.blink:
  ld de, BG_MAP + 14 * 32 + 4
  call QueueText
.input:
  ldh a, [hPressed]
  and KEY_START | KEY_A
  ret z

StartGame:
  call ClearScore
  xor a
  ld [wLevel], a
  ld a, 3
  ld [wBalls], a
  ld a, 40
  ld [wTempo], a
  ld a, -1
  ld [wLayout], a
  ld a, 68
  ld [wPaddleX], a
  ld a, STATE_PLAY
  ld [wState], a

NextLevel:
  call ScreenOff
  ld a, [wLevel]
  add a, 1
  daa
  ld [wLevel], a
  ld a, [wLayout]
  inc a
  cp 3
  jr c, .layout
  xor a
.layout:
  ld [wLayout], a
  ld a, [wTempo]
  cp 220
  jr nc, .tempo
  add a, 24
  ld [wTempo], a
.tempo:
  call ClearOam
  ld hl, wShards
  ld bc, SHARDS * 3
  call Clear
  call DrawField
  call FillBricks
  ld hl, TextHud
  ld de, BG_MAP
  call Print
  ld de, HUD_SCORE
  call QueueScore
  ld a, [wLevel]
  ld de, HUD_LEVEL
  call QueueBcd
  call QueueBalls
  ; The queue survives ScreenOn and is flushed in the next VBlank.
  call StickBall
  jp ScreenOn

StickBall:
  ld a, 1
  ld [wStuck], a
  xor a
  ld [wCombo], a
  ld [wBallX], a
  ld [wBallY], a
  ret

QueueBalls:
  ld a, [wBalls]
  add a, $30
  ld de, HUD_BALLS
  jp QueueTile

; ---------------------------------------------------------------- play

GameUpdate:
  ld a, [wState]
  or a
  jp z, UpdateTitle
  dec a
  jr nz, .over
  call MovePaddle
  ld a, [wStuck]
  or a
  jr nz, .ride
  call MoveBall
  ; A second step now and then sets the overall speed of the level.
  ld hl, wTempoSum
  ld a, [wTempo]
  add a, [hl]
  ld [hl], a
  jr nc, .finish
  ld a, [wStuck] ; the first step may have lost the ball
  or a
  call z, MoveBall
  jr .finish
.ride:
  call RidePaddle
.finish:
  ld a, [wState]
  dec a
  ret nz
  call MoveShards
  call Draw
  ld a, [wLeft]
  or a
  ret nz
  ld hl, SfxLevel
  call PlayPulse
  jp NextLevel
.over:
  call MoveShards
  call Draw
  ldh a, [hPressed]
  and KEY_START | KEY_A
  ret z
  call ShowTitle
  jp ScreenOn

MovePaddle:
  ldh a, [hKeys]
  ld b, a
  ld c, 2
  bit 5, b
  jr z, .speed
  ld c, 4
.speed:
  ld hl, wPaddleX
  bit 0, b
  jr z, .left
  ld a, [hl]
  add a, c
  cp FIELD_RIGHT - PADDLE_WIDTH
  jr c, .right_ok
  ld a, FIELD_RIGHT - PADDLE_WIDTH
.right_ok:
  ld [hl], a
.left:
  bit 1, b
  ret z
  ld a, [hl]
  sub c
  cp FIELD_LEFT
  jr nc, .left_ok
  ld a, FIELD_LEFT
.left_ok:
  ld [hl], a
  ret

RidePaddle:
  ld a, [wPaddleX]
  add a, 11
  ld [wBallX + 1], a
  ld a, PADDLE_Y - BALL_SIZE
  ld [wBallY + 1], a
  ldh a, [hPressed]
  and KEY_A
  ret z
  xor a
  ld [wStuck], a
  ld hl, Launch
  ld de, wSpeedX
  ld bc, 4
  call Copy
  ld hl, SfxPaddle
  jp PlayPulse

; Adds the 16-bit speed at DE to the position at HL. Returns the new whole
; pixel in A. HL and DE end up on the whole-number bytes.
Advance:
  ld a, [de]
  add a, [hl]
  ld [hl+], a
  inc de
  ld a, [de]
  adc a, [hl]
  ld [hl], a
  ret

; Takes the last Advance back.
Retreat:
  dec hl
  dec de
  ld a, [de]
  ld c, a
  ld a, [hl]
  sub c
  ld [hl+], a
  inc de
  ld a, [de]
  ld c, a
  ld a, [hl]
  sbc a, c
  ld [hl], a
  ret

; Negates the 16-bit value whose high byte is at DE.
Negate:
  dec de
  ld a, [de]
  cpl
  add a, 1
  ld [de], a
  inc de
  ld a, [de]
  cpl
  adc a, 0
  ld [de], a
  ret

MoveBall:
  ; Horizontal step: side walls, then bricks at the leading edge.
  ld hl, wBallX
  ld de, wSpeedX
  call Advance
  cp FIELD_LEFT
  jr c, .wall_x
  cp FIELD_RIGHT - BALL_SIZE + 1
  jr nc, .wall_x
  ld b, a
  ld a, [de]
  add a, a
  jr c, .probe_x
  ld a, b
  add a, BALL_SIZE - 1
  ld b, a
.probe_x:
  ld a, [wBallY + 1]
  add a, BALL_SIZE / 2
  ld c, a
  call HitBrick
  jr nc, .vertical
  jr .bounce_x
.wall_x:
  call WallSound
.bounce_x:
  ld hl, wBallX + 1
  ld de, wSpeedX + 1
  call Retreat
  call Negate

.vertical:
  ld hl, wBallY
  ld de, wSpeedY
  call Advance
  cp FIELD_TOP
  jr c, .ceiling
  cp 144
  jr nc, LoseBall
  ld c, a
  ld a, [de]
  add a, a
  jr c, .probe_y
  ; Moving down: the bottom edge leads and the paddle matters.
  ld a, c
  add a, BALL_SIZE
  ld c, a
  cp PADDLE_Y
  jr c, .probe_y
  cp PADDLE_Y + 6
  jr nc, .probe_y
  ld a, [wPaddleX]
  sub BALL_SIZE - 1
  ld b, a
  ld a, [wBallX + 1]
  sub b
  cp PADDLE_WIDTH + BALL_SIZE - 1
  jr c, HitPaddle
.probe_y:
  ld a, [wBallX + 1]
  add a, BALL_SIZE / 2
  ld b, a
  call HitBrick
  ret nc
  jr .bounce_y
.ceiling:
  call WallSound
.bounce_y:
  ld hl, wBallY + 1
  ld de, wSpeedY + 1
  call Retreat
  jp Negate

; A = 0-28, where the ball met the paddle. The spot picks the angle.
HitPaddle:
  srl a
  srl a
  add a, a
  add a, a
  ld e, a
  ld d, 0
  ld hl, Angles
  add hl, de
  ld de, wSpeedX
  ld bc, 4
  call Copy
  ld a, PADDLE_Y - BALL_SIZE
  ld [wBallY + 1], a
  xor a
  ld [wCombo], a
  ld hl, SfxPaddle
  jp PlayPulse

LoseBall:
  ld hl, SfxLose
  call PlayNoise
  call StickBall
  ld hl, wBalls
  dec [hl]
  call QueueBalls
  ld a, [wBalls]
  or a
  ret nz
  ld a, STATE_OVER
  ld [wState], a
  ld hl, TextOver
  ld de, BG_MAP + 11 * 32 + 5
  jp QueueText

WallSound:
  ld hl, SfxWall
  jp PlayPulse

; If pixel (B, C) is inside a brick, damages it and returns carry.
HitBrick:
  ld a, c
  sub BRICK_TOP
  jr c, .none
  srl a
  srl a
  srl a
  cp BRICK_ROWS
  jr nc, .none
  ld d, a ; row
  ld a, b
  sub FIELD_LEFT
  jr c, .none
  swap a
  and $0f
  cp BRICK_COLUMNS
  jr nc, .none
  ld e, a ; column
  ; Index = row * 9 + column
  ld a, d
  add a, a
  add a, a
  add a, a
  add a, d
  add a, e
  ld c, a
  ld b, 0
  ld hl, wBricks
  add hl, bc
  ld a, [hl]
  or a
  jr z, .none
  ; Strong bricks (3) crack to 1, the others break.
  cp 3
  ld a, 0
  jr nz, .store
  inc a
.store:
  ld [hl], a
  push de
  call QueueBrick
  pop de
  ld a, [hl]
  or a
  jr nz, .sound
  ld hl, wLeft
  dec [hl]
  call AddShard
.sound:
  call ComboHit
  scf
  ret
.none:
  or a
  ret

; Raises the combo, scores 10 per combo step and plays the next chime.
ComboHit:
  ld hl, wCombo
  ld a, [hl]
  cp 9
  jr nc, .capped
  inc a
  ld [hl], a
.capped:
  push af
  swap a
  ld e, a
  ld d, 0
  call AddScore
  ld de, HUD_SCORE
  call QueueScore
  pop af
  ld e, a
  ld d, 0
  ld hl, Chimes - 1
  add hl, de
  ld a, [hl]
  call NotePeriod
  xor a
  ldh [rNR10], a
  ld a, $80
  ldh [rNR11], a
  ld a, $b2
  ldh [rNR12], a
  ld a, e
  ldh [rNR13], a
  ld a, d
  or $80
  ldh [rNR14], a
  ret

; Map address of brick row D, column E in DE.
BrickAddress:
  push hl
  ld a, d
  add a, BRICK_TOP / 8
  ld l, a
  ld h, 0
  add hl, hl
  add hl, hl
  add hl, hl
  add hl, hl
  add hl, hl
  ld a, e
  add a, a
  inc a
  add a, l
  ld l, a
  ld a, h
  or high(BG_MAP)
  ld d, a
  ld e, l
  pop hl
  ret

; Left tile for brick kind A at map address DE; empty cells show the backdrop.
BrickTile:
  or a
  jr z, .empty
  dec a
  add a, a
  add a, T_BRICK
  ret
.empty:
  ; 2x2 backdrop: tile = T_BACK + (row & 1) * 2 + (column & 1)
  ld a, e
  and $20
  swap a
  ld b, a
  ld a, e
  and 1
  or b
  add a, T_BACK
  ret

; Queues both tiles of brick kind A at row D, column E. Keeps HL.
QueueBrick:
  ld c, a
  call BrickAddress
  ld a, c
  call BrickTile
  call QueueTile
  call .second
  jp QueueTile
; The right half: next tile of a brick, or the other backdrop column.
.second:
  inc de
  ld a, c
  or a
  jr z, BrickTile
  add a, a
  add a, T_BRICK - 1
  ret

; ------------------------------------------------------------- shards

; Drops a shard from brick row D, column E.
AddShard:
  ld a, [wNextShard]
  inc a
  cp SHARDS
  jr c, .slot
  xor a
.slot:
  ld [wNextShard], a
  ld c, a
  add a, a
  add a, c
  ld c, a
  ld b, 0
  ld hl, wShards
  add hl, bc
  ld [hl], SHARD_LIFE
  inc hl
  ld a, d
  add a, a
  add a, a
  add a, a
  add a, BRICK_TOP
  ld [hl+], a
  ld a, e
  swap a
  add a, FIELD_LEFT + 4
  ld [hl], a
  ret

MoveShards:
  ld hl, wShards
  ld b, SHARDS
.loop:
  ld a, [hl]
  or a
  jr z, .skip
  dec [hl]
  inc hl
  ld a, [hl]
  add a, 2
  ld [hl+], a
  inc hl
  jr .next
.skip:
  inc hl
  inc hl
  inc hl
.next:
  dec b
  jr nz, .loop
  ret

; ------------------------------------------------------------- drawing

Draw:
  ld hl, OAM_BALL
  ld a, [wBallY + 1]
  add a, 16
  ld b, a
  ld a, [wState]
  cp STATE_OVER
  jr nz, .ball
  ld b, 0
.ball:
  ld a, b
  ld [hl+], a
  ld a, [wBallX + 1]
  add a, 8
  ld [hl+], a
  ld a, T_BALL
  ld [hl+], a
  xor a
  ld [hl+], a

  ld a, [wPaddleX]
  add a, 8
  ld b, a
  ld c, T_PADDLE
.paddle:
  ld a, PADDLE_Y + 16
  ld [hl+], a
  ld a, b
  ld [hl+], a
  add a, 8
  ld b, a
  ld a, c
  ld [hl+], a
  inc c
  xor a
  ld [hl+], a
  ld a, c
  cp T_PADDLE + 3
  jr c, .paddle

  ld de, wShards
  ld b, SHARDS
.shard:
  ld a, [de]
  inc de
  ld c, a
  ld a, [de]
  inc de
  add a, 16
  inc c
  dec c
  jr nz, .visible
  xor a
.visible:
  ld [hl+], a
  ld a, [de]
  inc de
  add a, 8
  ld [hl+], a
  ld a, T_SHARD
  ld [hl+], a
  ; Tumble by flipping.
  ld a, c
  swap a
  add a, a
  and $60
  ld [hl+], a
  dec b
  jr nz, .shard
  ret

ClearOam:
  ld hl, wOam
  ld bc, 160
  jp Clear

; Draws the HUD row, frame and backdrop. LCD off.
DrawField:
  ld hl, BG_MAP
  ld bc, 32 * 32
  call Clear
  ld hl, BG_MAP + 32
  ld bc, 20
  ld a, T_BEAM
  call Fill
  ld de, BG_MAP + 64
  ld c, 16
.row:
  ld a, T_PILLAR
  ld [de], a
  inc de
  ld b, 18
.cell:
  push bc
  xor a
  call BrickTile
  pop bc
  ld [de], a
  inc de
  dec b
  jr nz, .cell
  ld a, T_PILLAR
  ld [de], a
  ld hl, 13
  add hl, de
  ld d, h
  ld e, l
  dec c
  jr nz, .row
  ret

; Copies layout wLayout into wBricks and draws it. LCD off.
FillBricks:
  ld hl, Layouts
  ld a, [wLayout]
  ld bc, BRICKS
.select:
  or a
  jr z, .selected
  add hl, bc
  dec a
  jr .select
.selected:
  ld de, wBricks
  call Copy
  xor a
  ld [wLeft], a
  ld hl, wBricks
  ld d, 0
.row:
  ld e, 0
.brick:
  push de
  ld a, [hl+]
  or a
  jr z, .next
  ld c, a
  push hl
  ld hl, wLeft
  inc [hl]
  pop hl
  call BrickAddress
  ld a, c
  call BrickTile
  ld [de], a
  inc de
  inc a
  ld [de], a
.next:
  pop de
  inc e
  ld a, e
  cp BRICK_COLUMNS
  jr c, .brick
  inc d
  ld a, d
  cp BRICK_ROWS
  jr c, .row
  ret

; ---------------------------------------------------------------- data

TextTitle:
  db "BRICK  BLITZ", 0
TextStart:
  db "PRESS START", 0
TextBlank:
  db $09, $0a, $09, $0a, $09, $0a, $09, $0a, $09, $0a, $09, 0
TextOver:
  db "GAME OVER", 0
TextHud:
  db "        LV    BALL  ", 0

; Launch and bounce velocities: x, y as signed 8.8.
Launch:
  dw $00b0, -$01a0
Angles:
  dw -$01a0, -$0100
  dw -$0130, -$0160
  dw -$0090, -$01a8
  dw -$0030, -$01b8
  dw $0048, -$01b8
  dw $00a0, -$01a0
  dw $0130, -$0160
  dw $01a0, -$0100

; One note per combo step
Chimes:
  db C5, D5, E5, G5, A5, C6, D6, E6, G6

; NR10-NR14
SfxPaddle:
  db $00, $80, $a1, $06, $87
SfxWall:
  db $00, $40, $61, $39, $87
SfxLevel:
  db $36, $80, $f3, $00, $86
; NR41-NR44
SfxLose:
  db $00, $f4, $72, $80

Melody:
  db C4, 0, E4, 0, G4, 0, E4, 0, A4, 0, G4, 0, E4, 0, D4, 0
  db F4, 0, A4, 0, C5, 0, A4, 0, G4, 0, E4, 0, D4, 0, G3, 0
Bass:
  db C4, 0, 0, C4, G3, 0, C4, 0, A3, 0, 0, A3, E4, 0, A3, 0
  db F3, 0, 0, F3, C4, 0, F3, 0, G3, 0, 0, G3, D4, 0, B3, 0

; Brick kinds: 1 light, 2 dark, 3 takes two hits
Layouts:
  db 3, 3, 3, 3, 3, 3, 3, 3, 3
  db 2, 2, 2, 2, 2, 2, 2, 2, 2
  db 1, 1, 1, 1, 1, 1, 1, 1, 1
  db 2, 2, 2, 2, 2, 2, 2, 2, 2
  db 1, 1, 1, 1, 1, 1, 1, 1, 1
  db 0, 0, 0, 0, 0, 0, 0, 0, 0

  db 0, 0, 0, 0, 3, 0, 0, 0, 0
  db 0, 0, 0, 2, 2, 2, 0, 0, 0
  db 0, 0, 1, 1, 3, 1, 1, 0, 0
  db 0, 2, 2, 2, 2, 2, 2, 2, 0
  db 1, 1, 1, 3, 3, 3, 1, 1, 1
  db 2, 2, 0, 0, 0, 0, 0, 2, 2

  db 3, 0, 2, 0, 3, 0, 2, 0, 3
  db 0, 1, 0, 1, 0, 1, 0, 1, 0
  db 2, 0, 3, 0, 2, 0, 3, 0, 2
  db 0, 1, 0, 1, 0, 1, 0, 1, 0
  db 3, 0, 2, 0, 3, 0, 2, 0, 3
  db 1, 1, 1, 1, 1, 1, 1, 1, 1

BgTiles:
  ; $01 pillar
  px "31122233"
  px "31122233"
  px "31122233"
  px "33333333"
  px "31122233"
  px "31122233"
  px "31122233"
  px "33333333"
  ; $02 beam
  px "33333333"
  px "11131111"
  px "11131111"
  px "22232222"
  px "22232222"
  px "22232222"
  px "33333333"
  px "........"
  ; $03-$04 light brick
  px "33333333"
  px "3......."
  px "3.111111"
  px "3.111111"
  px "3.111111"
  px "3.111111"
  px "31111111"
  px "33333333"
  px "33333333"
  px ".......3"
  px "11111123"
  px "11111123"
  px "11111123"
  px "11111123"
  px "22222223"
  px "33333333"
  ; $05-$06 dark brick
  px "33333333"
  px "31111111"
  px "31222222"
  px "31222222"
  px "31222222"
  px "31222222"
  px "32222222"
  px "33333333"
  px "33333333"
  px "11111113"
  px "22222223"
  px "22222223"
  px "22222223"
  px "22222223"
  px "22222223"
  px "33333333"
  ; $07-$08 strong brick
  px "33333333"
  px "32222222"
  px "32333333"
  px "323.3333"
  px "32333333"
  px "32333333"
  px "32222222"
  px "33333333"
  px "33333333"
  px "22222223"
  px "33333323"
  px "333.3323"
  px "33333323"
  px "33333323"
  px "22222223"
  px "33333333"
  ; $09-$0c backdrop, 2x2
  px "........"
  px "........"
  px "........"
  px "...1...."
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "........"
  px "...1...."
  px "........"
  px "........"
  px "........"
  px "........"
BgTilesEnd:

SpriteTiles:
  ; paddle
  px "..333333"
  px ".3222111"
  px "32221111"
  px "32222222"
  px ".3222222"
  px "..333333"
  px "........"
  px "........"
  px "33333333"
  px "11111111"
  px "11111111"
  px "22222222"
  px "22222222"
  px "33333333"
  px "........"
  px "........"
  px "333333.."
  px "1112223."
  px "11112223"
  px "22222223"
  px "2222223."
  px "333333.."
  px "........"
  px "........"
  ; ball
  px "..33...."
  px ".3113..."
  px "311223.."
  px "312223.."
  px ".3223..."
  px "..33...."
  px "........"
  px "........"
  ; shard
  px "........"
  px "..33...."
  px ".3123..."
  px ".31223.."
  px "..3223.."
  px "...33..."
  px "........"
  px "........"
SpriteTilesEnd:
