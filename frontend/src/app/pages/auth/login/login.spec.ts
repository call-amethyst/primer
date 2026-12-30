import { Api, ApiError } from '../../../api';
import { vi } from 'vitest';
import { provideRouter } from '@angular/router';
import { ComponentFixture, TestBed } from '@angular/core/testing';
import { Login } from './login';

describe('Login', () => {
  let component: Login;
  let fixture: ComponentFixture<Login>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      providers: [provideRouter([])],
      imports: [Login],
    }).compileComponents();

    fixture = TestBed.createComponent(Login);
    component = fixture.componentInstance;
    await fixture.whenStable();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});

it('keeps failed sign-in feedback next to the password and clears it on input', async () => {
  const login = vi.fn().mockRejectedValue(new ApiError(401));
  TestBed.configureTestingModule({
    imports: [Login],
    providers: [provideRouter([]), { provide: Api, useValue: { login } }],
  });
  const fixture = TestBed.createComponent(Login);
  fixture.detectChanges();
  await fixture.componentInstance.submit();
  fixture.detectChanges();
  const element: HTMLElement = fixture.nativeElement;
  const password = element.querySelector('input[name=password]')!;
  const alert = element.querySelector('form [role=alert]')!;
  expect(password.getAttribute('aria-describedby')).toBe(alert.id);
  expect(alert.textContent).toContain('Riot-ID oder Passwort');
  password.dispatchEvent(new Event('input', { bubbles: true }));
  fixture.detectChanges();
  expect(alert.textContent).toBe('');
});
