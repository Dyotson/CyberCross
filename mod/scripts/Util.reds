module CyberCross

// Writes a line to cybercross.log through the core. Does nothing while the core is not up.
public func CCLog(level: Uint32, text: String) {
  CC_Log(level, text);
}

// Shows a short message in the game's warning slot at the top of the screen, the same
// channel the game uses for "restricted area" style notices. This is the one place the
// mod talks to the player.
public func CCShowMessage(game: GameInstance, text: String, kind: SimpleMessageType, seconds: Float) {
  if !GameInstance.IsValid(game) || StrLen(text) == 0 {
    return;
  }
  let blackboard: ref<IBlackboard> = GameInstance.GetBlackboardSystem(game).Get(GetAllBlackboardDefs().UI_Notifications);
  if !IsDefined(blackboard) {
    return;
  }
  let message: SimpleScreenMessage;
  message.isShown = true;
  message.duration = seconds;
  message.message = text;
  message.type = kind;
  blackboard.SetVariant(GetAllBlackboardDefs().UI_Notifications.WarningMessage, ToVariant(message), true);
}

// Wraps an angle in degrees into -180 .. 180.
public func CCWrapDegrees(angle: Float) -> Float {
  let a: Float = angle;
  while a > 180.0 {
    a -= 360.0;
  }
  while a < -180.0 {
    a += 360.0;
  }
  return a;
}

// The signed shortest turn from one heading to another, in degrees.
public func CCAngleDelta(from: Float, to: Float) -> Float {
  return CCWrapDegrees(to - from);
}

// Horizontal length of a vector.
public func CCLength2D(v: Vector4) -> Float {
  return Vector4.Length2D(v);
}

// Converts a percentage in 0 .. 100 to the integer the core expects.
public func CCPercentToU32(value: Float) -> Uint32 {
  let clamped: Float = ClampF(value, 0.0, 100.0);
  return Cast<Uint32>(clamped + 0.5);
}

// Product a * conjugate(b) of two unit quaternions: the rotation that takes b to a.
public func CCQuatDelta(a: Quaternion, b: Quaternion) -> Quaternion {
  let q: Quaternion;
  q.r = a.r * b.r + a.i * b.i + a.j * b.j + a.k * b.k;
  q.i = -a.r * b.i + a.i * b.r - a.j * b.k + a.k * b.j;
  q.j = -a.r * b.j + a.i * b.k + a.j * b.r - a.k * b.i;
  q.k = -a.r * b.k - a.i * b.j + a.j * b.i + a.k * b.r;
  return q;
}

// Angular velocity in radians per second that turns quaternion b into a over dt seconds.
public func CCAngularVelocity(a: Quaternion, b: Quaternion, dt: Float) -> Vector4 {
  let result: Vector4;
  if dt <= 0.0001 {
    return result;
  }
  let d: Quaternion = CCQuatDelta(a, b);
  if d.r < 0.0 {
    d.i = -d.i;
    d.j = -d.j;
    d.k = -d.k;
    d.r = -d.r;
  }
  let sine: Float = SqrtF(d.i * d.i + d.j * d.j + d.k * d.k);
  if sine < 0.000001 {
    return result;
  }
  let angle: Float = 2.0 * AsinF(ClampF(sine, 0.0, 1.0));
  let rate: Float = angle / dt / sine;
  result.X = d.i * rate;
  result.Y = d.j * rate;
  result.Z = d.k * rate;
  return result;
}

// Builds a vector from components. Assigning the fields works the same in every compiler
// version, which a constructor call does not.
public func CCVector(x: Float, y: Float, z: Float, w: Float) -> Vector4 {
  let v: Vector4;
  v.X = x;
  v.Y = y;
  v.Z = z;
  v.W = w;
  return v;
}

// Whether a text has the shape of an invite: twenty characters of code once dashes and
// blanks are taken out, with or without an address behind "@" or "#". The core decides
// whether it is a valid one; this only keeps the menus from offering whatever else the
// clipboard holds.
public func CCLooksLikeInvite(text: String) -> Bool {
  let code: String = text;
  let cut: Int32 = StrFindFirst(code, "@");
  if cut >= 0 {
    code = StrLeft(code, cut);
  }
  cut = StrFindFirst(code, "#");
  if cut >= 0 {
    code = StrLeft(code, cut);
  }
  code = StrReplaceAll(code, "-", "");
  code = StrReplaceAll(code, " ", "");
  code = StrReplaceAll(code, "\n", "");
  code = StrReplaceAll(code, "\r", "");
  code = StrReplaceAll(code, "\t", "");
  return StrLen(code) == 20;
}
