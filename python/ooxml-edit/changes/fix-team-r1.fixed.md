- A dispatch on an object that is neither a `Session` nor a `SessionView` (a wrapper around a session)
  raises `TypeError` saying so, with the way out: pass `session.view(roles=..., context={...})`, whose
  context reaches every handler of its calls as the caller. Before, a wrapped session's call of a host
  tool was refused as "the application's own tool", which it is not. The refusal of a real
  application's own tool naming a document the host holds is unchanged.
