package server

func Register(app *fiber.App, h *Handler) {
	app.Post("/api/session/logout", h.Logout)
}
