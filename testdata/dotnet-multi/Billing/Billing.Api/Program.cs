namespace Billing.Api
{
    public class Program
    {
        public static void Main(string[] args)
        {
            var builder = WebApplication.CreateBuilder(args);
            builder.Services.AddScoped<IPaymentService, PaymentService>();
            builder.Services.AddHostedService<NightlyWorker>();
            var app = builder.Build();
            app.UseMiddleware<ErrorMiddleware>();
            app.Run();
        }
    }

    public class ErrorMiddleware
    {
        public ErrorMiddleware(RequestDelegate next) { }
        public Task Invoke(HttpContext context) { return Task.CompletedTask; }
    }

    public class NightlyWorker : BackgroundService
    {
        protected override Task ExecuteAsync(CancellationToken token) { return Task.CompletedTask; }
    }
}
